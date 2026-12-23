//! Ported from apps/desktop/src/main/window/window-corners.ts (51 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WindowCornerState {
    pub full_screen: bool,
    pub maximized: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct WindowEdgeGeometry {
    /// [top, right, bottom, left]
    pub insets: [i32; 4],
    /// [topLeft, topRight, bottomRight, bottomLeft]
    pub corners: [f32; 4],
}

const DARWIN_RADII: [(i32, f32); 3] = [(26, 20.0), (25, 16.0), (0, 10.0)];
const WIN32_RADII: [(i32, f32); 2] = [(22000, 8.0), (0, 0.0)];

/// window-corners.ts: windowCornerRadius
pub fn window_corner_radius(platform: &str, release: &str, state: WindowCornerState) -> f32 {
    if state.full_screen {
        return 0.0;
    }
    if platform == "darwin" {
        let trimmed = release.trim_start();
        let end = trimmed
            .bytes()
            .take_while(|b| b.is_ascii_digit() || *b == b'-' || *b == b'+')
            .count();
        let darwin = trimmed
            .get(..end)
            .and_then(|s| s.parse::<i32>().ok())
            .unwrap_or(0);
        return DARWIN_RADII
            .iter()
            .find(|(min, _)| darwin >= *min)
            .map(|(_, radius)| *radius)
            .unwrap_or(0.0);
    }
    if platform == "win32" {
        if state.maximized {
            return 0.0;
        }
        let build = release
            .split('.')
            .nth(2)
            .and_then(|part| part.trim().parse::<i32>().ok())
            .unwrap_or(0);
        return WIN32_RADII
            .iter()
            .find(|(min, _)| build >= *min)
            .map(|(_, radius)| *radius)
            .unwrap_or(0.0);
    }
    0.0
}

/// window-corners.ts: windowBorderWidth
pub fn window_border_width(platform: &str, state: WindowCornerState) -> i32 {
    if platform == "darwin" && !state.full_screen {
        1
    } else {
        0
    }
}

/// window-corners.ts: windowEdgeGeometry
pub fn window_edge_geometry(
    bounds: (i32, i32, i32, i32),
    content: (i32, i32),
    radius: f32,
    border: i32,
) -> WindowEdgeGeometry {
    let (x, y, width, height) = bounds;
    let left = x <= 1;
    let top = y <= 1;
    let right = x + width >= content.0 - 1;
    let bottom = y + height >= content.1 - 1;
    let corner = (radius - border as f32).max(0.0);
    WindowEdgeGeometry {
        insets: [
            if top { border } else { 0 },
            if right { border } else { 0 },
            if bottom { border } else { 0 },
            if left { border } else { 0 },
        ],
        corners: [
            if top && left { corner } else { 0.0 },
            if top && right { corner } else { 0.0 },
            if bottom && right { corner } else { 0.0 },
            if bottom && left { corner } else { 0.0 },
        ],
    }
}

pub fn window_corners_self_checks() -> Result<(), String> {
    if window_corner_radius("darwin", "25.1.0", WindowCornerState::default()) != 16.0 {
        return Err("darwin 25".into());
    }
    if window_corner_radius("darwin", "26.0.0", WindowCornerState::default()) != 20.0 {
        return Err("darwin 26".into());
    }
    if window_corner_radius("darwin", "24.6.0", WindowCornerState::default()) != 10.0 {
        return Err("darwin 24".into());
    }
    if window_corner_radius("darwin", "garbage", WindowCornerState::default()) != 10.0 {
        return Err("darwin fallback".into());
    }
    if window_corner_radius("darwin", "26.0.0", WindowCornerState { full_screen: true, maximized: false }) != 0.0 {
        return Err("fullscreen".into());
    }
    if window_corner_radius("win32", "10.0.22631", WindowCornerState::default()) != 8.0 {
        return Err("win11".into());
    }
    if window_corner_radius("win32", "10.0.19045", WindowCornerState::default()) != 0.0 {
        return Err("win10".into());
    }
    if window_corner_radius("win32", "10.0.22631", WindowCornerState { full_screen: false, maximized: true }) != 0.0 {
        return Err("maximized".into());
    }
    if window_corner_radius("linux", "6.1", WindowCornerState::default()) != 0.0 {
        return Err("linux".into());
    }
    if window_border_width("darwin", WindowCornerState::default()) != 1 {
        return Err("darwin border".into());
    }
    if window_border_width("darwin", WindowCornerState { full_screen: true, maximized: false }) != 0 {
        return Err("darwin fullscreen border".into());
    }
    if window_border_width("win32", WindowCornerState::default()) != 0 {
        return Err("win border".into());
    }
    let geo = window_edge_geometry((0, 0, 1000, 800), (1000, 800), 10.0, 1);
    if geo.insets != [1, 1, 1, 1] || geo.corners != [9.0, 9.0, 9.0, 9.0] {
        return Err(format!("fullscreen geometry: {geo:?}"));
    }
    let geo = window_edge_geometry((10, 10, 1000, 800), (1200, 900), 10.0, 0);
    if geo.insets != [0, 0, 0, 0] || geo.corners != [0.0, 0.0, 0.0, 0.0] {
        return Err(format!("floating geometry: {geo:?}"));
    }
    let geo = window_edge_geometry((0, 0, 1000, 800), (1000, 800), 10.0, 2);
    if geo.corners != [8.0, 8.0, 8.0, 8.0] {
        return Err("corner minus border".into());
    }
    let geo = window_edge_geometry((0, 0, 1000, 800), (1000, 800), 1.0, 2);
    if geo.corners != [0.0, 0.0, 0.0, 0.0] {
        return Err("corner clamp".into());
    }
    Ok(())
}
