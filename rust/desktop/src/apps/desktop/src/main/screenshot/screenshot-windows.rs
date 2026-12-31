//! Ported from apps/desktop/src/main/screenshot/screenshot-windows.ts (145 lines).
//! Window enumeration runs through the native helper binary; the parsing,
//! intersection and per-display mapping are pure and ported here.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowListUnits {
    Points,
    Pixels,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NativeWindow {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NativeWindowList {
    pub units: WindowListUnits,
    pub windows: Vec<NativeWindow>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RegionRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DisplayLike {
    pub id: String,
    pub bounds: RegionRect,
    pub scale_factor: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenshotWindowCandidate {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

fn executable_name(platform: &str) -> Option<&'static str> {
    match platform {
        "darwin" | "macos" => Some("screenshot-window-list"),
        "win32" | "windows" => Some("screenshot-window-list.exe"),
        _ => None,
    }
}

pub fn screenshot_window_list_executable_path(
    name: &str,
    is_packaged: bool,
    resources_path: &str,
    app_path: &str,
) -> String {
    if is_packaged {
        Path::new(resources_path)
            .join("screenshot-window-list")
            .join(name)
            .to_string_lossy()
            .to_string()
    } else {
        Path::new(app_path)
            .join("native")
            .join("screenshot-window-list")
            .join("dist")
            .join(name)
            .to_string_lossy()
            .to_string()
    }
}

pub fn list_screenshot_windows(
    list: Option<&NativeWindowList>,
    displays: &[DisplayLike],
    monitors: &std::collections::HashMap<String, RegionRect>,
    platform: &str,
) -> std::collections::HashMap<String, Vec<ScreenshotWindowCandidate>> {
    if executable_name(platform).is_none() {
        return displays
            .iter()
            .map(|display| (display.id.clone(), Vec::new()))
            .collect();
    }
    let Some(list) = list else {
        return displays
            .iter()
            .map(|display| (display.id.clone(), Vec::new()))
            .collect();
    };
    candidates_by_display(list, displays, monitors, matches!(platform, "win32" | "windows"))
}

/// screenshot-windows.ts: isNativeWindow
pub fn is_native_window(value: &Value) -> bool {
    let Some(obj) = value.as_object() else {
        return false;
    };
    let id_ok = obj.get("id").map(|v| v.is_string() || v.is_number()).unwrap_or(false);
    if !id_ok {
        return false;
    }
    let parts_ok = ["x", "y", "width", "height"].iter().all(|key| {
        obj.get(*key)
            .and_then(|v| v.as_f64())
            .map(|n| n.is_finite())
            .unwrap_or(false)
    });
    if !parts_ok {
        return false;
    }
    obj.get("width").and_then(|v| v.as_f64()).unwrap_or(0.0) > 0.0
        && obj.get("height").and_then(|v| v.as_f64()).unwrap_or(0.0) > 0.0
}

/// screenshot-windows.ts: parseList — units must be points|pixels, windows are
/// filtered and capped at 2000.
pub fn parse_list(stdout: &str) -> Option<NativeWindowList> {
    let value: Value = serde_json::from_str(stdout).ok()?;
    let obj = value.as_object()?;
    let units = match obj.get("units")?.as_str()? {
        "points" => WindowListUnits::Points,
        "pixels" => WindowListUnits::Pixels,
        _ => return None,
    };
    let windows = obj.get("windows")?.as_array()?;
    let mut parsed: Vec<NativeWindow> = Vec::new();
    for window in windows {
        if !is_native_window(window) {
            continue;
        }
        let obj = window.as_object()?;
        let id = match obj.get("id")? {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        parsed.push(NativeWindow {
            id,
            x: obj.get("x")?.as_f64()?,
            y: obj.get("y")?.as_f64()?,
            width: obj.get("width")?.as_f64()?,
            height: obj.get("height")?.as_f64()?,
        });
        if parsed.len() >= 2_000 {
            break;
        }
    }
    Some(NativeWindowList { units, windows: parsed })
}

/// screenshot-windows.ts: intersect — anything under 8x8 is dropped.
pub fn intersect(a: RegionRect, b: RegionRect) -> Option<RegionRect> {
    let x = a.x.max(b.x);
    let y = a.y.max(b.y);
    let right = (a.x + a.width).min(b.x + b.width);
    let bottom = (a.y + a.height).min(b.y + b.height);
    if right - x < 8.0 || bottom - y < 8.0 {
        return None;
    }
    Some(RegionRect { x, y, width: right - x, height: bottom - y })
}

/// screenshot-windows.ts: candidatesByDisplay
pub fn candidates_by_display(
    list: &NativeWindowList,
    displays: &[DisplayLike],
    monitors: &std::collections::HashMap<String, RegionRect>,
    win32: bool,
) -> std::collections::HashMap<String, Vec<ScreenshotWindowCandidate>> {
    let mut result: std::collections::HashMap<String, Vec<ScreenshotWindowCandidate>> = displays
        .iter()
        .map(|display| (display.id.clone(), Vec::new()))
        .collect();
    for display in displays {
        let pixels = win32 && list.units == WindowListUnits::Pixels;
        let monitor = if pixels { monitors.get(&display.id).copied() } else { None };
        let bounds = monitor.unwrap_or(display.bounds);
        let ratio_x = if monitor.is_none() {
            display.bounds.width / bounds.width
        } else {
            1.0 / display.scale_factor
        };
        let ratio_y = if monitor.is_none() {
            display.bounds.height / bounds.height
        } else {
            1.0 / display.scale_factor
        };
        for window in &list.windows {
            let rect = RegionRect { x: window.x, y: window.y, width: window.width, height: window.height };
            let Some(visible) = intersect(rect, bounds) else {
                continue;
            };
            if visible.width * ratio_x < 8.0 || visible.height * ratio_y < 8.0 {
                continue;
            }
            if let Some(entries) = result.get_mut(&display.id) {
                entries.push(ScreenshotWindowCandidate {
                    x: (visible.x - bounds.x) * ratio_x,
                    y: (visible.y - bounds.y) * ratio_y,
                    width: visible.width * ratio_x,
                    height: visible.height * ratio_y,
                });
            }
        }
    }
    result
}

/// screenshot-windows.ts: fakeCandidatesByDisplay
pub fn fake_candidates_by_display(
    displays: &[DisplayLike],
) -> std::collections::HashMap<String, Vec<ScreenshotWindowCandidate>> {
    displays
        .iter()
        .map(|display| {
            (
                display.id.clone(),
                vec![
                    ScreenshotWindowCandidate {
                        x: (display.bounds.width * 0.08).round(),
                        y: (display.bounds.height * 0.09).round(),
                        width: (display.bounds.width * 0.58).round(),
                        height: (display.bounds.height * 0.64).round(),
                    },
                    ScreenshotWindowCandidate {
                        x: (display.bounds.width * 0.42).round(),
                        y: (display.bounds.height * 0.22).round(),
                        width: (display.bounds.width * 0.48).round(),
                        height: (display.bounds.height * 0.56).round(),
                    },
                ],
            )
        })
        .collect()
}

pub fn screenshot_windows_self_checks() -> Result<(), String> {
    let list = parse_list(
        r#"{"units":"pixels","windows":[
            {"id":"w1","x":0,"y":0,"width":800,"height":600},
            {"id":2,"x":100,"y":100,"width":0,"height":10},
            {"id":"w3","x":100,"y":100,"width":300,"height":200},
            {"id":"w4","x":"bad","y":0,"width":10,"height":10}
        ]}"#,
    )
    .ok_or_else(|| "parse list".to_string())?;
    if list.units != WindowListUnits::Pixels || list.windows.len() != 2 {
        return Err(format!("parsed: {list:?}"));
    }
    if parse_list(r#"{"units":"inches","windows":[]}"#).is_some() {
        return Err("units".into());
    }
    if parse_list("not json").is_some() {
        return Err("invalid json".into());
    }
    let displays = vec![DisplayLike {
        id: "d1".into(),
        bounds: RegionRect { x: 0.0, y: 0.0, width: 1000.0, height: 800.0 },
        scale_factor: 1.0,
    }];
    let mapped = candidates_by_display(&list, &displays, &std::collections::HashMap::new(), true);
    let entries = mapped.get("d1").ok_or_else(|| "display key".to_string())?;
    if entries.len() != 2 {
        return Err(format!("candidate count: {}", entries.len()));
    }
    if entries[0] != (ScreenshotWindowCandidate { x: 0.0, y: 0.0, width: 800.0, height: 600.0 }) {
        return Err(format!("first candidate: {:?}", entries[0]));
    }
    let clipped = intersect(
        RegionRect { x: 900.0, y: 700.0, width: 200.0, height: 200.0 },
        RegionRect { x: 0.0, y: 0.0, width: 1000.0, height: 800.0 },
    )
    .ok_or_else(|| "intersect".to_string())?;
    if clipped != (RegionRect { x: 900.0, y: 700.0, width: 100.0, height: 100.0 }) {
        return Err(format!("clipped: {clipped:?}"));
    }
    if intersect(
        RegionRect { x: 0.0, y: 0.0, width: 4.0, height: 4.0 },
        RegionRect { x: 0.0, y: 0.0, width: 1000.0, height: 800.0 },
    )
    .is_some()
    {
        return Err("tiny intersection".into());
    }
    let fake = fake_candidates_by_display(&displays);
    let entries = fake.get("d1").ok_or_else(|| "fake key".to_string())?;
    if entries.len() != 2 || entries[0].width != 580.0 || entries[1].height != 448.0 {
        return Err(format!("fake candidates: {entries:?}"));
    }
    Ok(())
}
