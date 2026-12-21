//! Port of `apps/desktop/src/renderer/screenshot/geometry.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/screenshot/geometry.ts";
pub const TS_LINES: usize = 123;
pub const MIN_SELECTION_SIZE: f64 = 8.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point { pub x: f64, pub y: f64 }

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect { pub x: f64, pub y: f64, pub width: f64, pub height: f64 }

impl AsRef<Rect> for Rect { fn as_ref(&self) -> &Rect { self } }

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size { pub width: f64, pub height: f64 }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResizeHandle { Nw, N, Ne, E, Se, S, Sw, W }

impl ResizeHandle {
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value {
            "nw" => Self::Nw, "n" => Self::N, "ne" => Self::Ne, "e" => Self::E,
            "se" => Self::Se, "s" => Self::S, "sw" => Self::Sw, "w" => Self::W, _ => return None,
        })
    }
    pub fn from_compass(north: bool, west: bool) -> Self {
        match (north, west) { (true, true) => Self::Nw, (true, false) => Self::Ne, (false, true) => Self::Sw, (false, false) => Self::Se }
    }
    fn contains(self, ch: char) -> bool {
        let name = match self { Self::Nw => "nw", Self::N => "n", Self::Ne => "ne", Self::E => "e", Self::Se => "se", Self::S => "s", Self::Sw => "sw", Self::W => "w" };
        name.contains(ch)
    }
}

pub fn contains_point(rect: Rect, point: Point) -> bool {
    point.x >= rect.x && point.y >= rect.y && point.x <= rect.x + rect.width && point.y <= rect.y + rect.height
}

pub fn candidate_at_point<'a, T: AsRef<Rect>>(candidates: &'a [T], point: Point) -> Option<&'a T> {
    candidates.iter().find(|candidate| contains_point(*candidate.as_ref(), point))
}

pub fn subtract_rects(rect: Rect, occluders: &[Rect]) -> Vec<Rect> {
    let mut visible = vec![rect];
    for occluder in occluders {
        visible = visible.into_iter().flat_map(|part| {
            let left = part.x.max(occluder.x);
            let top = part.y.max(occluder.y);
            let right = (part.x + part.width).min(occluder.x + occluder.width);
            let bottom = (part.y + part.height).min(occluder.y + occluder.height);
            if left >= right || top >= bottom { return vec![part]; }
            [
                Rect { x: part.x, y: part.y, width: part.width, height: top - part.y },
                Rect { x: part.x, y: top, width: left - part.x, height: bottom - top },
                Rect { x: right, y: top, width: part.x + part.width - right, height: bottom - top },
                Rect { x: part.x, y: bottom, width: part.width, height: part.y + part.height - bottom },
            ].into_iter().filter(|p| p.width > 0.0 && p.height > 0.0).collect()
        }).collect();
        if visible.is_empty() { break; }
    }
    visible
}

fn js_round(v: f64) -> f64 {
    if v.is_finite() { (v + 0.5).floor() } else { v }
}

pub fn source_point(point: Point, ratio_x: f64, ratio_y: f64) -> Point {
    Point { x: js_round(point.x * ratio_x), y: js_round(point.y * ratio_y) }
}

pub fn display_rect(rect: Rect, ratio_x: f64, ratio_y: f64) -> Rect {
    Rect { x: rect.x / ratio_x, y: rect.y / ratio_y, width: rect.width / ratio_x, height: rect.height / ratio_y }
}

pub fn source_rect(rect: Rect, ratio_x: f64, ratio_y: f64) -> Rect {
    Rect { x: js_round(rect.x * ratio_x), y: js_round(rect.y * ratio_y), width: js_round(rect.width * ratio_x).max(1.0), height: js_round(rect.height * ratio_y).max(1.0) }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ResizeOptions { pub centered: bool, pub aspect_ratio: Option<f64>, pub minimum_size: Option<f64> }

pub fn resize_rect(rect: Rect, handle: ResizeHandle, delta: Point, bounds: Rect, options: ResizeOptions) -> Rect {
    let direction_x = if handle.contains('w') { -1.0 } else if handle.contains('e') { 1.0 } else { 0.0 };
    let direction_y = if handle.contains('n') { -1.0 } else if handle.contains('s') { 1.0 } else { 0.0 };
    let origin_x = if options.centered || direction_x == 0.0 { 0.5 } else if direction_x < 0.0 { 1.0 } else { 0.0 };
    let origin_y = if options.centered || direction_y == 0.0 { 0.5 } else if direction_y < 0.0 { 1.0 } else { 0.0 };
    let anchor_x = rect.x + rect.width * origin_x;
    let anchor_y = rect.y + rect.height * origin_y;
    let max_width = if origin_x == 0.5 { 2.0 * (anchor_x - bounds.x).min(bounds.x + bounds.width - anchor_x) } else if origin_x == 1.0 { anchor_x - bounds.x } else { bounds.x + bounds.width - anchor_x };
    let max_height = if origin_y == 0.5 { 2.0 * (anchor_y - bounds.y).min(bounds.y + bounds.height - anchor_y) } else if origin_y == 1.0 { anchor_y - bounds.y } else { bounds.y + bounds.height - anchor_y };
    let factor = if options.centered { 2.0 } else { 1.0 };
    let minimum = options.minimum_size.unwrap_or(MIN_SELECTION_SIZE);
    let mut width = rect.width + direction_x * delta.x * factor;
    let mut height = rect.height + direction_y * delta.y * factor;
    if let Some(ratio) = options.aspect_ratio {
        if direction_x == 0.0 || (direction_y != 0.0 && delta.y.abs() * ratio > delta.x.abs()) { width = height * ratio; }
        width = max_width.min(max_height * ratio).min((minimum).max(minimum * ratio).max(width));
        height = width / ratio;
    } else {
        width = max_width.min(minimum.max(width));
        height = max_height.min(minimum.max(height));
    }
    Rect { x: anchor_x - width * origin_x, y: anchor_y - height * origin_y, width, height }
}

pub fn move_rect(rect: Rect, delta: Point, bounds: Rect) -> Rect {
    Rect {
        x: (rect.x + delta.x).max(bounds.x).min(bounds.x + bounds.width - rect.width),
        y: (rect.y + delta.y).max(bounds.y).min(bounds.y + bounds.height - rect.height),
        ..rect
    }
}

pub fn draw_rect(start: Point, point: Point, bounds: Rect, options: ResizeOptions) -> Rect {
    let handle = ResizeHandle::from_compass(point.y < start.y, point.x < start.x);
    resize_rect(Rect { x: start.x, y: start.y, width: 0.0, height: 0.0 }, handle, Point { x: point.x - start.x, y: point.y - start.y }, bounds, ResizeOptions { minimum_size: Some(0.0), ..options })
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ToolbarMetrics { pub width: f64, pub height: f64, pub row_height: Option<f64> }

pub fn toolbar_position(selection: Rect, viewport: Size, toolbar: ToolbarMetrics, anchor: Option<Point>) -> Point {
    let gap = 10.0;
    let width = toolbar.width.min((viewport.width - gap * 2.0).max(0.0));
    let height = toolbar.height.min((viewport.height - gap * 2.0).max(0.0));
    let row_height = toolbar.row_height.unwrap_or(height).min(height);
    let max_x = (viewport.width - width - gap).max(gap);
    let max_y = (viewport.height - height - gap).max(gap);
    let x = match anchor { Some(a) => a.x - width / 2.0, None => selection.x + selection.width - width }.max(gap).min(max_x);
    let below = selection.y + selection.height + gap;
    let above = selection.y - row_height - gap;
    let mut outside: Vec<f64> = [below, above].into_iter().filter(|y| *y >= gap && y + row_height <= viewport.height - gap).collect();
    if !outside.is_empty() {
        if let Some(anchor) = anchor {
            outside.sort_by(|a, b| (a + row_height / 2.0 - anchor.y).abs().partial_cmp(&(b + row_height / 2.0 - anchor.y).abs()).unwrap_or(std::cmp::Ordering::Equal));
        }
        let y = if outside[0] == above { selection.y - height - gap } else { below };
        return Point { x, y: y.max(gap).min(max_y) };
    }
    let preferred = match anchor {
        None => selection.y + selection.height - height - gap,
        Some(a) => if a.y + gap + row_height <= viewport.height - gap { a.y + gap } else { a.y - height - gap },
    };
    Point { x, y: preferred.max(gap).min(max_y) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn geometry_operations_match_ts() {
        let r = Rect { x: 10.0, y: 10.0, width: 100.0, height: 50.0 };
        assert!(contains_point(r, Point { x: 10.0, y: 10.0 }));
        assert!(!contains_point(r, Point { x: 111.0, y: 10.0 }));
        assert_eq!(candidate_at_point(&[r], Point { x: 20.0, y: 20.0 }), Some(&r));
        let pieces = subtract_rects(r, &[Rect { x: 50.0, y: 20.0, width: 30.0, height: 20.0 }]);
        assert_eq!(pieces.len(), 4);
        let area: f64 = pieces.iter().map(|p| p.width * p.height).sum();
        assert_eq!(area, 100.0 * 50.0 - 30.0 * 20.0);
        assert_eq!(source_point(Point { x: 10.4, y: 3.5 }, 2.0, 2.0), Point { x: 21.0, y: 7.0 });
        assert_eq!(source_rect(Rect { x: 1.0, y: 1.0, width: 0.1, height: 0.1 }, 2.0, 2.0).width, 1.0);
        let bounds = Rect { x: 0.0, y: 0.0, width: 500.0, height: 400.0 };
        let resized = resize_rect(r, ResizeHandle::Se, Point { x: 30.0, y: 20.0 }, bounds, ResizeOptions::default());
        assert_eq!(resized, Rect { x: 10.0, y: 10.0, width: 130.0, height: 70.0 });
        let centered = resize_rect(r, ResizeHandle::E, Point { x: 30.0, y: 0.0 }, bounds, ResizeOptions { centered: true, ..Default::default() });
        assert_eq!((centered.x, centered.width), (0.0, 120.0));
        let drawn = draw_rect(Point { x: 100.0, y: 100.0 }, Point { x: 40.0, y: 70.0 }, bounds, ResizeOptions::default());
        assert_eq!(drawn, Rect { x: 40.0, y: 70.0, width: 60.0, height: 30.0 });
        let moved = move_rect(r, Point { x: -500.0, y: 500.0 }, bounds);
        assert_eq!((moved.x, moved.y), (0.0, 350.0));
        let pos = toolbar_position(r, Size { width: 500.0, height: 400.0 }, ToolbarMetrics { width: 120.0, height: 40.0, row_height: None }, None);
        assert_eq!(pos, Point { x: 10.0, y: 70.0 });
    }
}