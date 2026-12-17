// Screenshot selection geometry (apps/desktop/src/renderer/screenshot/geometry.ts).

const SHOT_MIN_SELECTION: f32 = 8.0;

const SHOT_LOUPE_PIXELS: i32 = 17;

const SHOT_LOUPE_ZOOM: f32 = 8.0;

const SHOT_LOUPE_SIZE: f32 = 136.0;

const SHOT_LOUPE_PANEL_H: f32 = 216.0;

const SHOT_COLORS: [&str; 8] = [
    "#ff3b30", "#ff9500", "#ffcc00", "#34c759", "#00c7be", "#1783ff", "#af52de", "#ffffff",
];

const SHOT_NUMBER_BG: [(&str, &str); 8] = [
    ("#ff3b30", "#dc3028"),
    ("#ff9500", "#b35f00"),
    ("#ffcc00", "#907300"),
    ("#34c759", "#23843a"),
    ("#00c7be", "#00837d"),
    ("#1783ff", "#1672e0"),
    ("#af52de", "#9b42ce"),
    ("#ffffff", "#737373"),
];

fn shot_source_pixel(
    point: (f32, f32),
    display_w: f32,
    display_h: f32,
    source_w: u32,
    source_h: u32,
) -> (i32, i32) {
    if display_w <= 0.0 || display_h <= 0.0 || source_w == 0 || source_h == 0 {
        return (0, 0);
    }
    let x = (point.0 * source_w as f32 / display_w).floor() as i32;
    let y = (point.1 * source_h as f32 / display_h).floor() as i32;
    (
        x.clamp(0, source_w as i32 - 1),
        y.clamp(0, source_h as i32 - 1),
    )
}

fn shot_loupe_scale(display_w: f32, display_h: f32) -> f32 {
    (1.0f32)
        .min((display_w - 24.0) / SHOT_LOUPE_SIZE)
        .min((display_h - 24.0) / SHOT_LOUPE_PANEL_H)
}

fn shot_loupe_position(point: (f32, f32), display_w: f32, display_h: f32) -> (f32, f32) {
    let margin = 12.0f32;
    let gap = 16.0f32;
    let scale = shot_loupe_scale(display_w, display_h);
    let width = SHOT_LOUPE_SIZE * scale;
    let height = SHOT_LOUPE_PANEL_H * scale;
    let right = point.0 + gap;
    let bottom = point.1 + gap;
    let x = if right + width <= display_w - margin {
        right
    } else {
        point.0 - gap - width
    };
    let y = if bottom + height <= display_h - margin {
        bottom
    } else {
        point.1 - gap - height
    };
    (
        x.clamp(margin, (display_w - width - margin).max(margin)),
        y.clamp(margin, (display_h - height - margin).max(margin)),
    )
}

fn shot_sample_tile(
    rgba: &[u8],
    w: u32,
    h: u32,
    center: (i32, i32),
) -> (Vec<(u8, u8, u8, u8)>, (u8, u8, u8, u8)) {
    let radius = (SHOT_LOUPE_PIXELS - 1) / 2;
    let dark = (0x17u8, 0x17u8, 0x17u8, 255u8);
    let mut tile = Vec::with_capacity((SHOT_LOUPE_PIXELS * SHOT_LOUPE_PIXELS) as usize);
    let mut center_pixel = dark;
    for ty in 0..SHOT_LOUPE_PIXELS {
        for tx in 0..SHOT_LOUPE_PIXELS {
            let sx = center.0 + tx - radius;
            let sy = center.1 + ty - radius;
            let px = if sx >= 0 && sy >= 0 && (sx as u32) < w && (sy as u32) < h {
                let i = ((sy as u32 * w + sx as u32) * 4) as usize;
                if i + 3 < rgba.len() {
                    (rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3])
                } else {
                    dark
                }
            } else {
                dark
            };
            if tx == radius && ty == radius {
                center_pixel = px;
            }
            tile.push(px);
        }
    }
    (tile, center_pixel)
}

fn shot_fit_pin_size(width: u32, height: u32) -> (u32, u32) {
    let (w, h) = (width.max(1) as f32, height.max(1) as f32);
    let scale = (1.0f32).max(120.0 / w).max(80.0 / h).min(720.0 / w).min(560.0 / h);
    (
        (w * scale).round().max(120.0) as u32,
        (h * scale).round().max(80.0) as u32,
    )
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ShotPinEdge {
    Top,
    Bottom,
    Left,
    Right,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

fn shot_pin_edge_at(x: f32, y: f32, width: f32, height: f32) -> Option<ShotPinEdge> {
    let horizontal = if x < 6.0 {
        -1
    } else if x >= width - 6.0 {
        1
    } else {
        0
    };
    let vertical = if y < 6.0 {
        -1
    } else if y >= height - 6.0 {
        1
    } else {
        0
    };
    Some(match (vertical, horizontal) {
        (0, 0) => return None,
        (-1, -1) => ShotPinEdge::TopLeft,
        (-1, 1) => ShotPinEdge::TopRight,
        (1, -1) => ShotPinEdge::BottomLeft,
        (1, 1) => ShotPinEdge::BottomRight,
        (-1, 0) => ShotPinEdge::Top,
        (1, 0) => ShotPinEdge::Bottom,
        (0, -1) => ShotPinEdge::Left,
        _ => ShotPinEdge::Right,
    })
}

fn shot_resize_pinned_bounds(
    bounds: (i32, i32, i32, i32),
    area: (i32, i32, i32, i32),
    edge: ShotPinEdge,
    delta_x: f32,
    delta_y: f32,
) -> (i32, i32, i32, i32) {
    let (bx, by, bw, bh) = bounds;
    let (ax, ay, aw, ah) = area;
    let horizontal =
        if matches!(edge, ShotPinEdge::Left | ShotPinEdge::TopLeft | ShotPinEdge::BottomLeft) {
            -delta_x / bw.max(1) as f32
        } else if matches!(edge, ShotPinEdge::Right | ShotPinEdge::TopRight | ShotPinEdge::BottomRight) {
            delta_x / bw.max(1) as f32
        } else {
            0.0
        };
    let vertical =
        if matches!(edge, ShotPinEdge::Top | ShotPinEdge::TopLeft | ShotPinEdge::TopRight) {
            -delta_y / bh.max(1) as f32
        } else if matches!(edge, ShotPinEdge::Bottom | ShotPinEdge::BottomLeft | ShotPinEdge::BottomRight) {
            delta_y / bh.max(1) as f32
        } else {
            0.0
        };
    let delta = if horizontal.abs() >= vertical.abs() {
        horizontal
    } else {
        vertical
    };
    let maximum = ((aw as f32 / bw.max(1) as f32).min(ah as f32 / bh.max(1) as f32)).max(0.01);
    let minimum = (80.0f32 / bw.max(1) as f32).max(60.0 / bh.max(1) as f32);
    let scale = maximum.min(((1.0 + delta).max(minimum.min(maximum))));
    let width = (bw as f32 * scale).round() as i32;
    let height = (bh as f32 * scale).round() as i32;
    let x = if matches!(edge, ShotPinEdge::Left | ShotPinEdge::TopLeft | ShotPinEdge::BottomLeft) {
        bx + bw - width
    } else {
        bx
    };
    let y = if matches!(edge, ShotPinEdge::Top | ShotPinEdge::TopLeft | ShotPinEdge::TopRight) {
        by + bh - height
    } else {
        by
    };
    (
        x.clamp(ax, (ax + aw - width).max(ax)),
        y.clamp(ay, (ay + ah - height).max(ay)),
        width,
        height,
    )
}

fn shot_move_rect(
    rect: (f32, f32, f32, f32),
    delta: (f32, f32),
    bounds: (f32, f32, f32, f32),
) -> (f32, f32, f32, f32) {
    let (x, y, w, h) = rect;
    let (bx, by, bw, bh) = bounds;
    (
        (x + delta.0).max(bx).min(bx + bw - w),
        (y + delta.1).max(by).min(by + bh - h),
        w,
        h,
    )
}

fn shot_resize_rect_with_minimum(
    rect: (f32, f32, f32, f32),
    handle: &str,
    delta: (f32, f32),
    bounds: (f32, f32, f32, f32),
    centered: bool,
    aspect_ratio: Option<f32>,
    minimum: f32,
) -> (f32, f32, f32, f32) {
    let (x, y, w, h) = rect;
    let (bx, by, bw, bh) = bounds;
    let dir_x = if handle.contains('w') {
        -1.0
    } else if handle.contains('e') {
        1.0
    } else {
        0.0
    };
    let dir_y = if handle.contains('n') {
        -1.0
    } else if handle.contains('s') {
        1.0
    } else {
        0.0
    };
    let origin_x = if centered || dir_x == 0.0 {
        0.5
    } else if dir_x < 0.0 {
        1.0
    } else {
        0.0
    };
    let origin_y = if centered || dir_y == 0.0 {
        0.5
    } else if dir_y < 0.0 {
        1.0
    } else {
        0.0
    };
    let anchor_x = x + w * origin_x;
    let anchor_y = y + h * origin_y;
    let max_w = if origin_x == 0.5 {
        2.0 * (anchor_x - bx).min(bx + bw - anchor_x)
    } else if origin_x == 1.0 {
        anchor_x - bx
    } else {
        bx + bw - anchor_x
    };
    let max_h = if origin_y == 0.5 {
        2.0 * (anchor_y - by).min(by + bh - anchor_y)
    } else if origin_y == 1.0 {
        anchor_y - by
    } else {
        by + bh - anchor_y
    };
    let factor = if centered { 2.0 } else { 1.0 };
    let mut width = w + dir_x * delta.0 * factor;
    let mut height = h + dir_y * delta.1 * factor;
    if let Some(ratio) = aspect_ratio {
        if dir_x == 0.0 || (dir_y != 0.0 && delta.1.abs() * ratio > delta.0.abs()) {
            width = height * ratio;
        }
        width = width.max(minimum.max(minimum * ratio)).min(max_w.min(max_h * ratio));
        height = width / ratio;
    } else {
        width = width.max(minimum).min(max_w);
        height = height.max(minimum).min(max_h);
    }
    (anchor_x - width * origin_x, anchor_y - height * origin_y, width, height)
}

fn shot_resize_rect(
    rect: (f32, f32, f32, f32),
    handle: &str,
    delta: (f32, f32),
    bounds: (f32, f32, f32, f32),
    centered: bool,
    aspect_ratio: Option<f32>,
) -> (f32, f32, f32, f32) {
    shot_resize_rect_with_minimum(rect, handle, delta, bounds, centered, aspect_ratio, SHOT_MIN_SELECTION)
}

fn shot_draw_rect(
    start: (f32, f32),
    point: (f32, f32),
    bounds: (f32, f32, f32, f32),
    centered: bool,
    aspect_ratio: Option<f32>,
) -> (f32, f32, f32, f32) {
    let handle = format!(
        "{}{}",
        if point.1 < start.1 { 'n' } else { 's' },
        if point.0 < start.0 { 'w' } else { 'e' }
    );
    let (x, y, w, h) = shot_resize_rect_with_minimum(
        (start.0, start.1, 0.0, 0.0),
        &handle,
        (point.0 - start.0, point.1 - start.1),
        bounds,
        centered,
        aspect_ratio,
        0.0,
    );
    let w = if aspect_ratio.is_some() { w } else { w.max(0.0) };
    let h = if aspect_ratio.is_some() { h } else { h.max(0.0) };
    (x, y, w, h)
}

fn shot_toolbar_position(
    selection: (f32, f32, f32, f32),
    viewport_w: f32,
    viewport_h: f32,
    toolbar_w: f32,
    toolbar_h: f32,
    row_height: f32,
    anchor: Option<(f32, f32)>,
) -> (f32, f32) {
    let gap = 10.0f32;
    let width = toolbar_w.min((viewport_w - gap * 2.0).max(0.0));
    let height = toolbar_h.min((viewport_h - gap * 2.0).max(0.0));
    let row_height = row_height.min(height);
    let max_x = (viewport_w - width - gap).max(gap);
    let max_y = (viewport_h - height - gap).max(gap);
    let x = match anchor {
        Some(a) => (a.0 - width / 2.0).clamp(gap, max_x),
        None => (selection.0 + selection.2 - width).clamp(gap, max_x),
    };
    let below = selection.1 + selection.3 + gap;
    let above = selection.1 - row_height - gap;
    let mut outside: Vec<f32> = Vec::new();
    if below >= gap && below + row_height <= viewport_h - gap {
        outside.push(below);
    }
    if above >= gap && above + row_height <= viewport_h - gap {
        outside.push(above);
    }
    if !outside.is_empty() {
        if let Some(a) = anchor {
            outside.sort_by(|p, q| {
                (p + row_height / 2.0 - a.1)
                    .abs()
                    .partial_cmp(&(q + row_height / 2.0 - a.1).abs())
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        }
        let y = if outside[0] == above {
            selection.1 - height - gap
        } else {
            below
        };
        return (x, y.clamp(gap, max_y));
    }
    let preferred = match anchor {
        None => selection.1 + selection.3 - height - gap,
        Some(a) => {
            if a.1 + gap + row_height <= viewport_h - gap {
                a.1 + gap
            } else {
                a.1 - height - gap
            }
        }
    };
    (x, preferred.clamp(gap, max_y))
}

const SHOT_CRC_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xedb88320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
};

fn shot_suggested_filename() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86400);
    let tod = secs.rem_euclid(86400);
    let (hh, mm, ss) = (tod / 3600, (tod % 3600) / 60, tod % 60);
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (30398 + yoe * 4 - yoe / 100) / 1461 - yoe / 4;
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!(
        "Kimi-Screenshot-{:04}{:02}{:02}-{:02}{:02}{:02}.png",
        year, m, d, hh, mm, ss
    )
}

fn shot_dist_segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 <= 0.0 {
        0.0
    } else {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
    };
    let cx = a.0 + dx * t;
    let cy = a.1 + dy * t;
    ((p.0 - cx) * (p.0 - cx) + (p.1 - cy) * (p.1 - cy)).sqrt()
}

fn shot_ann_contains(a: &ShotAnnotation, p: (f32, f32), scale: f32) -> bool {
    let tol = (a.stroke_width / 2.0 + 4.0 * scale).max(6.0 * scale);
    match a.kind {
        ShotTool::Line => shot_dist_segment(p, (a.x1, a.y1), (a.x2, a.y2)) <= tol,
        ShotTool::Arrow => shot_dist_segment(p, a.start, a.end) <= tol,
        ShotTool::Pen => {
            if a.points.len() == 1 {
                let q = a.points[0];
                ((p.0 - q.0) * (p.0 - q.0) + (p.1 - q.1) * (p.1 - q.1)).sqrt() <= tol
            } else {
                a.points
                    .windows(2)
                    .any(|w| shot_dist_segment(p, w[0], w[1]) <= tol)
            }
        }
        ShotTool::Number => {
            let r = a.font_size * 1.7 / 2.0 + tol;
            ((p.0 - a.left) * (p.0 - a.left) + (p.1 - a.top) * (p.1 - a.top)).sqrt() <= r
        }
        _ => {
            let (x, y, w, h) = a.bbox();
            p.0 >= x - tol && p.1 >= y - tol && p.0 <= x + w + tol && p.1 <= y + h + tol
        }
    }
}
const SHOT_MIN_SELECTION: f32 = 8.0;

const SHOT_LOUPE_PIXELS: i32 = 17;

const SHOT_LOUPE_ZOOM: f32 = 8.0;

const SHOT_LOUPE_SIZE: f32 = 136.0;

const SHOT_LOUPE_PANEL_H: f32 = 216.0;

const SHOT_COLORS: [&str; 8] = [
    "#ff3b30", "#ff9500", "#ffcc00", "#34c759", "#00c7be", "#1783ff", "#af52de", "#ffffff",
];

const SHOT_NUMBER_BG: [(&str, &str); 8] = [
    ("#ff3b30", "#dc3028"),
    ("#ff9500", "#b35f00"),
    ("#ffcc00", "#907300"),
    ("#34c759", "#23843a"),
    ("#00c7be", "#00837d"),
    ("#1783ff", "#1672e0"),
    ("#af52de", "#9b42ce"),
    ("#ffffff", "#737373"),
];

fn shot_source_pixel(
    point: (f32, f32),
    display_w: f32,
    display_h: f32,
    source_w: u32,
    source_h: u32,
) -> (i32, i32) {
    if display_w <= 0.0 || display_h <= 0.0 || source_w == 0 || source_h == 0 {
        return (0, 0);
    }
    let x = (point.0 * source_w as f32 / display_w).floor() as i32;
    let y = (point.1 * source_h as f32 / display_h).floor() as i32;
    (
        x.clamp(0, source_w as i32 - 1),
        y.clamp(0, source_h as i32 - 1),
    )
}

fn shot_loupe_scale(display_w: f32, display_h: f32) -> f32 {
    (1.0f32)
        .min((display_w - 24.0) / SHOT_LOUPE_SIZE)
        .min((display_h - 24.0) / SHOT_LOUPE_PANEL_H)
}

fn shot_loupe_position(point: (f32, f32), display_w: f32, display_h: f32) -> (f32, f32) {
    let margin = 12.0f32;
    let gap = 16.0f32;
    let scale = shot_loupe_scale(display_w, display_h);
    let width = SHOT_LOUPE_SIZE * scale;
    let height = SHOT_LOUPE_PANEL_H * scale;
    let right = point.0 + gap;
    let bottom = point.1 + gap;
    let x = if right + width <= display_w - margin {
        right
    } else {
        point.0 - gap - width
    };
    let y = if bottom + height <= display_h - margin {
        bottom
    } else {
        point.1 - gap - height
    };
    (
        x.clamp(margin, (display_w - width - margin).max(margin)),
        y.clamp(margin, (display_h - height - margin).max(margin)),
    )
}

fn shot_sample_tile(
    rgba: &[u8],
    w: u32,
    h: u32,
    center: (i32, i32),
) -> (Vec<(u8, u8, u8, u8)>, (u8, u8, u8, u8)) {
    let radius = (SHOT_LOUPE_PIXELS - 1) / 2;
    let dark = (0x17u8, 0x17u8, 0x17u8, 255u8);
    let mut tile = Vec::with_capacity((SHOT_LOUPE_PIXELS * SHOT_LOUPE_PIXELS) as usize);
    let mut center_pixel = dark;
    for ty in 0..SHOT_LOUPE_PIXELS {
        for tx in 0..SHOT_LOUPE_PIXELS {
            let sx = center.0 + tx - radius;
            let sy = center.1 + ty - radius;
            let px = if sx >= 0 && sy >= 0 && (sx as u32) < w && (sy as u32) < h {
                let i = ((sy as u32 * w + sx as u32) * 4) as usize;
                if i + 3 < rgba.len() {
                    (rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3])
                } else {
                    dark
                }
            } else {
                dark
            };
            if tx == radius && ty == radius {
                center_pixel = px;
            }
            tile.push(px);
        }
    }
    (tile, center_pixel)
}

fn shot_fit_pin_size(width: u32, height: u32) -> (u32, u32) {
    let (w, h) = (width.max(1) as f32, height.max(1) as f32);
    let scale = (1.0f32).max(120.0 / w).max(80.0 / h).min(720.0 / w).min(560.0 / h);
    (
        (w * scale).round().max(120.0) as u32,
        (h * scale).round().max(80.0) as u32,
    )
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ShotPinEdge {
    Top,
    Bottom,
    Left,
    Right,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

fn shot_pin_edge_at(x: f32, y: f32, width: f32, height: f32) -> Option<ShotPinEdge> {
    let horizontal = if x < 6.0 {
        -1
    } else if x >= width - 6.0 {
        1
    } else {
        0
    };
    let vertical = if y < 6.0 {
        -1
    } else if y >= height - 6.0 {
        1
    } else {
        0
    };
    Some(match (vertical, horizontal) {
        (0, 0) => return None,
        (-1, -1) => ShotPinEdge::TopLeft,
        (-1, 1) => ShotPinEdge::TopRight,
        (1, -1) => ShotPinEdge::BottomLeft,
        (1, 1) => ShotPinEdge::BottomRight,
        (-1, 0) => ShotPinEdge::Top,
        (1, 0) => ShotPinEdge::Bottom,
        (0, -1) => ShotPinEdge::Left,
        _ => ShotPinEdge::Right,
    })
}

fn shot_resize_pinned_bounds(
    bounds: (i32, i32, i32, i32),
    area: (i32, i32, i32, i32),
    edge: ShotPinEdge,
    delta_x: f32,
    delta_y: f32,
) -> (i32, i32, i32, i32) {
    let (bx, by, bw, bh) = bounds;
    let (ax, ay, aw, ah) = area;
    let horizontal =
        if matches!(edge, ShotPinEdge::Left | ShotPinEdge::TopLeft | ShotPinEdge::BottomLeft) {
            -delta_x / bw.max(1) as f32
        } else if matches!(edge, ShotPinEdge::Right | ShotPinEdge::TopRight | ShotPinEdge::BottomRight) {
            delta_x / bw.max(1) as f32
        } else {
            0.0
        };
    let vertical =
        if matches!(edge, ShotPinEdge::Top | ShotPinEdge::TopLeft | ShotPinEdge::TopRight) {
            -delta_y / bh.max(1) as f32
        } else if matches!(edge, ShotPinEdge::Bottom | ShotPinEdge::BottomLeft | ShotPinEdge::BottomRight) {
            delta_y / bh.max(1) as f32
        } else {
            0.0
        };
    let delta = if horizontal.abs() >= vertical.abs() {
        horizontal
    } else {
        vertical
    };
    let maximum = ((aw as f32 / bw.max(1) as f32).min(ah as f32 / bh.max(1) as f32)).max(0.01);
    let minimum = (80.0f32 / bw.max(1) as f32).max(60.0 / bh.max(1) as f32);
    let scale = maximum.min(((1.0 + delta).max(minimum.min(maximum))));
    let width = (bw as f32 * scale).round() as i32;
    let height = (bh as f32 * scale).round() as i32;
    let x = if matches!(edge, ShotPinEdge::Left | ShotPinEdge::TopLeft | ShotPinEdge::BottomLeft) {
        bx + bw - width
    } else {
        bx
    };
    let y = if matches!(edge, ShotPinEdge::Top | ShotPinEdge::TopLeft | ShotPinEdge::TopRight) {
        by + bh - height
    } else {
        by
    };
    (
        x.clamp(ax, (ax + aw - width).max(ax)),
        y.clamp(ay, (ay + ah - height).max(ay)),
        width,
        height,
    )
}

fn shot_move_rect(
    rect: (f32, f32, f32, f32),
    delta: (f32, f32),
    bounds: (f32, f32, f32, f32),
) -> (f32, f32, f32, f32) {
    let (x, y, w, h) = rect;
    let (bx, by, bw, bh) = bounds;
    (
        (x + delta.0).max(bx).min(bx + bw - w),
        (y + delta.1).max(by).min(by + bh - h),
        w,
        h,
    )
}

fn shot_resize_rect_with_minimum(
    rect: (f32, f32, f32, f32),
    handle: &str,
    delta: (f32, f32),
    bounds: (f32, f32, f32, f32),
    centered: bool,
    aspect_ratio: Option<f32>,
    minimum: f32,
) -> (f32, f32, f32, f32) {
    let (x, y, w, h) = rect;
    let (bx, by, bw, bh) = bounds;
    let dir_x = if handle.contains('w') {
        -1.0
    } else if handle.contains('e') {
        1.0
    } else {
        0.0
    };
    let dir_y = if handle.contains('n') {
        -1.0
    } else if handle.contains('s') {
        1.0
    } else {
        0.0
    };
    let origin_x = if centered || dir_x == 0.0 {
        0.5
    } else if dir_x < 0.0 {
        1.0
    } else {
        0.0
    };
    let origin_y = if centered || dir_y == 0.0 {
        0.5
    } else if dir_y < 0.0 {
        1.0
    } else {
        0.0
    };
    let anchor_x = x + w * origin_x;
    let anchor_y = y + h * origin_y;
    let max_w = if origin_x == 0.5 {
        2.0 * (anchor_x - bx).min(bx + bw - anchor_x)
    } else if origin_x == 1.0 {
        anchor_x - bx
    } else {
        bx + bw - anchor_x
    };
    let max_h = if origin_y == 0.5 {
        2.0 * (anchor_y - by).min(by + bh - anchor_y)
    } else if origin_y == 1.0 {
        anchor_y - by
    } else {
        by + bh - anchor_y
    };
    let factor = if centered { 2.0 } else { 1.0 };
    let mut width = w + dir_x * delta.0 * factor;
    let mut height = h + dir_y * delta.1 * factor;
    if let Some(ratio) = aspect_ratio {
        if dir_x == 0.0 || (dir_y != 0.0 && delta.1.abs() * ratio > delta.0.abs()) {
            width = height * ratio;
        }
        width = width.max(minimum.max(minimum * ratio)).min(max_w.min(max_h * ratio));
        height = width / ratio;
    } else {
        width = width.max(minimum).min(max_w);
        height = height.max(minimum).min(max_h);
    }
    (anchor_x - width * origin_x, anchor_y - height * origin_y, width, height)
}

fn shot_resize_rect(
    rect: (f32, f32, f32, f32),
    handle: &str,
    delta: (f32, f32),
    bounds: (f32, f32, f32, f32),
    centered: bool,
    aspect_ratio: Option<f32>,
) -> (f32, f32, f32, f32) {
    shot_resize_rect_with_minimum(rect, handle, delta, bounds, centered, aspect_ratio, SHOT_MIN_SELECTION)
}

fn shot_draw_rect(
    start: (f32, f32),
    point: (f32, f32),
    bounds: (f32, f32, f32, f32),
    centered: bool,
    aspect_ratio: Option<f32>,
) -> (f32, f32, f32, f32) {
    let handle = format!(
        "{}{}",
        if point.1 < start.1 { 'n' } else { 's' },
        if point.0 < start.0 { 'w' } else { 'e' }
    );
    let (x, y, w, h) = shot_resize_rect_with_minimum(
        (start.0, start.1, 0.0, 0.0),
        &handle,
        (point.0 - start.0, point.1 - start.1),
        bounds,
        centered,
        aspect_ratio,
        0.0,
    );
    let w = if aspect_ratio.is_some() { w } else { w.max(0.0) };
    let h = if aspect_ratio.is_some() { h } else { h.max(0.0) };
    (x, y, w, h)
}

fn shot_toolbar_position(
    selection: (f32, f32, f32, f32),
    viewport_w: f32,
    viewport_h: f32,
    toolbar_w: f32,
    toolbar_h: f32,
    row_height: f32,
    anchor: Option<(f32, f32)>,
) -> (f32, f32) {
    let gap = 10.0f32;
    let width = toolbar_w.min((viewport_w - gap * 2.0).max(0.0));
    let height = toolbar_h.min((viewport_h - gap * 2.0).max(0.0));
    let row_height = row_height.min(height);
    let max_x = (viewport_w - width - gap).max(gap);
    let max_y = (viewport_h - height - gap).max(gap);
    let x = match anchor {
        Some(a) => (a.0 - width / 2.0).clamp(gap, max_x),
        None => (selection.0 + selection.2 - width).clamp(gap, max_x),
    };
    let below = selection.1 + selection.3 + gap;
    let above = selection.1 - row_height - gap;
    let mut outside: Vec<f32> = Vec::new();
    if below >= gap && below + row_height <= viewport_h - gap {
        outside.push(below);
    }
    if above >= gap && above + row_height <= viewport_h - gap {
        outside.push(above);
    }
    if !outside.is_empty() {
        if let Some(a) = anchor {
            outside.sort_by(|p, q| {
                (p + row_height / 2.0 - a.1)
                    .abs()
                    .partial_cmp(&(q + row_height / 2.0 - a.1).abs())
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        }
        let y = if outside[0] == above {
            selection.1 - height - gap
        } else {
            below
        };
        return (x, y.clamp(gap, max_y));
    }
    let preferred = match anchor {
        None => selection.1 + selection.3 - height - gap,
        Some(a) => {
            if a.1 + gap + row_height <= viewport_h - gap {
                a.1 + gap
            } else {
                a.1 - height - gap
            }
        }
    };
    (x, preferred.clamp(gap, max_y))
}

const SHOT_CRC_TABLE: [u32; 256] = {
    let mut table = [0u32; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xedb88320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        table[i] = c;
        i += 1;
    }
    table
};

fn shot_suggested_filename() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86400);
    let tod = secs.rem_euclid(86400);
    let (hh, mm, ss) = (tod / 3600, (tod % 3600) / 60, tod % 60);
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (30398 + yoe * 4 - yoe / 100) / 1461 - yoe / 4;
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!(
        "Kimi-Screenshot-{:04}{:02}{:02}-{:02}{:02}{:02}.png",
        year, m, d, hh, mm, ss
    )
}

fn shot_dist_segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 <= 0.0 {
        0.0
    } else {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
    };
    let cx = a.0 + dx * t;
    let cy = a.1 + dy * t;
    ((p.0 - cx) * (p.0 - cx) + (p.1 - cy) * (p.1 - cy)).sqrt()
}

fn shot_ann_contains(a: &ShotAnnotation, p: (f32, f32), scale: f32) -> bool {
    let tol = (a.stroke_width / 2.0 + 4.0 * scale).max(6.0 * scale);
    match a.kind {
        ShotTool::Line => shot_dist_segment(p, (a.x1, a.y1), (a.x2, a.y2)) <= tol,
        ShotTool::Arrow => shot_dist_segment(p, a.start, a.end) <= tol,
        ShotTool::Pen => {
            if a.points.len() == 1 {
                let q = a.points[0];
                ((p.0 - q.0) * (p.0 - q.0) + (p.1 - q.1) * (p.1 - q.1)).sqrt() <= tol
            } else {
                a.points
                    .windows(2)
                    .any(|w| shot_dist_segment(p, w[0], w[1]) <= tol)
            }
        }
        ShotTool::Number => {
            let r = a.font_size * 1.7 / 2.0 + tol;
            ((p.0 - a.left) * (p.0 - a.left) + (p.1 - a.top) * (p.1 - a.top)).sqrt() <= r
        }
        _ => {
            let (x, y, w, h) = a.bbox();
            p.0 >= x - tol && p.1 >= y - tol && p.0 <= x + w + tol && p.1 <= y + h + tol
        }
    }
}
