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

/// Platform capture modes tested by `runScreenshotDiagnostics`.
pub fn diagnostics_modes_for_platform(platform: &str) -> &'static [&'static str] {
    match platform {
        "darwin" => &["all-shadows", "electron", "default", "display-shadows"],
        "win32" => &["electron", "electron-fast", "electron-bitmap"],
        _ => &["electron"],
    }
}

/// Max pixel edge across all displays scaled by `scaleFactor`.
pub fn diagnostics_max_edge(displays: &[(DiagnosticsRect, f64)]) -> u32 {
    let mut max_edge: f64 = 0.0;
    for (bounds, scale_factor) in displays {
        let edge = bounds.width.max(bounds.height) * scale_factor;
        if edge > max_edge {
            max_edge = edge;
        }
    }
    max_edge.ceil().max(0.0) as u32
}

#[derive(Clone, Debug, PartialEq)]
pub struct DiagnosticsFrame {
    pub display_id: String,
    pub width: u32,
    pub height: u32,
    pub file: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DiagnosticsModeResult {
    pub mode: String,
    pub duration_ms: u64,
    pub source_duration_ms: Option<u64>,
    pub encoding_duration_ms: Option<u64>,
    pub pixels_equal: Option<bool>,
    pub frames: Vec<DiagnosticsFrame>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DiagnosticsOverlayFrame {
    pub bounds: DiagnosticsRect,
    pub content_bounds: DiagnosticsRect,
    pub viewport: (u32, u32),
    pub native: Value,
    pub edge_difference: f64,
    pub file: String,
    pub desktop_file: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DiagnosticsOverlayAttempt {
    pub duration_ms: u64,
    pub frames: Vec<DiagnosticsOverlayFrame>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DiagnosticsReport {
    pub directory: String,
    pub exit_code: i32,
    pub results: Vec<DiagnosticsModeResult>,
    pub overlays: Vec<DiagnosticsOverlayAttempt>,
}

/// Platform host for `run_screenshot_diagnostics`.
pub trait ScreenshotDiagnosticsHost {
    fn platform(&self) -> &str;
    fn screen_permission(&self) -> String;
    fn create_temp_dir(&mut self) -> Result<String, String>;
    fn displays(&self) -> Vec<(String, DiagnosticsRect, f64)>;
    fn capture_mode(&mut self, mode: &str, max_edge: u32, directory: &str) -> Result<DiagnosticsModeResult, String>;
    fn run_overlay_check(&mut self, _directory: &str) -> Result<Vec<DiagnosticsOverlayAttempt>, String> {
        Ok(Vec::new())
    }
    fn write_report(&mut self, path: &str, json: &str) -> Result<(), String>;
}

pub struct DesktopScreenshotDiagnosticsHost {
    pub platform: String,
    pub permission: String,
    pub displays: Vec<(String, DiagnosticsRect, f64)>,
}

impl Default for DesktopScreenshotDiagnosticsHost {
    fn default() -> Self {
        Self {
            platform: if cfg!(windows) { "win32" } else if cfg!(target_os = "macos") { "darwin" } else { "linux" }.to_string(),
            permission: "granted".to_string(),
            displays: Vec::new(),
        }
    }
}

impl ScreenshotDiagnosticsHost for DesktopScreenshotDiagnosticsHost {
    fn platform(&self) -> &str { &self.platform }
    fn screen_permission(&self) -> String { self.permission.clone() }
    fn create_temp_dir(&mut self) -> Result<String, String> {
        let dir = std::env::temp_dir().join(format!("kimi-shot-diag-{}", std::process::id()));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        Ok(dir.to_string_lossy().to_string())
    }
    fn displays(&self) -> Vec<(String, DiagnosticsRect, f64)> { self.displays.clone() }
    fn capture_mode(&mut self, mode: &str, _max_edge: u32, _directory: &str) -> Result<DiagnosticsModeResult, String> {
        Err(format!("capture mode unavailable in headless host: {mode}"))
    }
    fn write_report(&mut self, path: &str, json: &str) -> Result<(), String> {
        std::fs::write(path, json).map_err(|e| e.to_string())
    }
}

/// Port of `runScreenshotDiagnostics`: enforces screen permission, runs every
/// platform capture mode, checks overlay edge differences against
/// `EDGE_DIFFERENCE_LIMIT`, persists `report.json`, and returns exit code 0/1.
pub fn run_screenshot_diagnostics(
    host: &mut dyn ScreenshotDiagnosticsHost,
    include_overlay: bool,
) -> Result<DiagnosticsReport, String> {
    let directory = host.create_temp_dir()?;
    let permission = if host.platform() == "darwin" {
        host.screen_permission()
    } else {
        "granted".to_string()
    };
    if permission != "granted" {
        return Err(format!("screen-permission:{permission}"));
    }
    let displays = host.displays();
    let max_edge = diagnostics_max_edge(
        &displays.iter().map(|(_, bounds, scale)| (*bounds, *scale)).collect::<Vec<_>>(),
    );
    let mut exit_code = 0;
    let mut overlays = Vec::new();
    if include_overlay {
        overlays = host.run_overlay_check(&directory)?;
        for attempt in &overlays {
            for frame in &attempt.frames {
                if frame.edge_difference > EDGE_DIFFERENCE_LIMIT {
                    exit_code = 1;
                }
                if frame.native.get("covered").and_then(Value::as_bool) == Some(false) {
                    exit_code = 1;
                }
            }
        }
    }
    let modes = diagnostics_modes_for_platform(host.platform());
    let mut results = Vec::with_capacity(modes.len());
    for mode in modes {
        match host.capture_mode(mode, max_edge, &directory) {
            Ok(result) => {
                if result.pixels_equal == Some(false) {
                    exit_code = 1;
                }
                results.push(result);
            }
            Err(error) => {
                exit_code = 1;
                results.push(DiagnosticsModeResult {
                    mode: (*mode).to_string(),
                    duration_ms: 0,
                    source_duration_ms: None,
                    encoding_duration_ms: None,
                    pixels_equal: None,
                    frames: Vec::new(),
                    error: Some(error),
                });
            }
        }
    }
    let report_json = json!({
        "displays": displays.iter().map(|(id, bounds, scale)| json!({
            "id": id,
            "bounds": { "x": bounds.x, "y": bounds.y, "width": bounds.width, "height": bounds.height },
            "scaleFactor": scale,
        })).collect::<Vec<_>>(),
        "results": results.iter().map(|r| json!({
            "mode": r.mode,
            "durationMs": r.duration_ms,
            "sourceDurationMs": r.source_duration_ms,
            "encodingDurationMs": r.encoding_duration_ms,
            "pixelsEqual": r.pixels_equal,
            "frames": r.frames.iter().map(|f| json!({
                "displayId": f.display_id,
                "width": f.width,
                "height": f.height,
                "file": f.file,
            })).collect::<Vec<_>>(),
            "error": r.error,
        })).collect::<Vec<_>>(),
        "overlays": overlays.iter().map(|o| json!({
            "durationMs": o.duration_ms,
            "frames": o.frames.iter().map(|f| json!({
                "bounds": { "x": f.bounds.x, "y": f.bounds.y, "width": f.bounds.width, "height": f.bounds.height },
                "contentBounds": { "x": f.content_bounds.x, "y": f.content_bounds.y, "width": f.content_bounds.width, "height": f.content_bounds.height },
                "viewport": { "width": f.viewport.0, "height": f.viewport.1 },
                "native": f.native,
                "edgeDifference": f.edge_difference,
                "file": f.file,
                "desktopFile": f.desktop_file,
            })).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
    });
    let report_path = Path::new(&directory).join("report.json").to_string_lossy().into_owned();
    host.write_report(&report_path, &serde_json::to_string_pretty(&report_json).unwrap_or_default())?;
    Ok(DiagnosticsReport {
        directory,
        exit_code,
        results,
        overlays,
    })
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
