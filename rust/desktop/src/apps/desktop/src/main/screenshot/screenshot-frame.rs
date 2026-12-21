//! Ported from apps/desktop/src/main/screenshot/screenshot-frame.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const SHOT_MIN_SELECTION: f32 = 8.0;
pub const SHOT_LOUPE_PIXELS: i32 = 17;
pub const SHOT_LOUPE_ZOOM: f32 = 8.0;
pub const SHOT_LOUPE_SIZE: f32 = 136.0;
pub const SHOT_LOUPE_PANEL_H: f32 = 216.0;
pub const SHOT_COLORS: [&str; 8] = [
    "#ff3b30", "#ff9500", "#ffcc00", "#34c759", "#00c7be", "#1783ff", "#af52de", "#ffffff",
];
pub const SHOT_NUMBER_BG: [(&str, &str); 8] = [
    ("#ff3b30", "#dc3028"),
    ("#ff9500", "#b35f00"),
    ("#ffcc00", "#907300"),
    ("#34c759", "#23843a"),
    ("#00c7be", "#00837d"),
    ("#1783ff", "#1672e0"),
    ("#af52de", "#9b42ce"),
    ("#ffffff", "#737373"),
];



#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ShotStyle {
    pub color: &'static str,
    pub width: f32,
    pub fill: bool,
    pub font_size: f32,
    pub pixel_size: f32,
}

impl Default for ShotStyle {
    fn default() -> Self {
        ShotStyle {
            color: SHOT_COLORS[0],
            width: 4.0,
            fill: false,
            font_size: 24.0,
            pixel_size: 16.0,
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct ShotAnnotation {
    pub id: u64,
    pub kind: ShotTool,
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
    pub stroke: String,
    pub fill: Option<String>,
    pub stroke_width: f32,
    pub opacity: f32,
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
    pub start: (f32, f32),
    pub end: (f32, f32),
    pub head_size: f32,
    pub points: Vec<(f32, f32)>,
    pub text: String,
    pub font_size: f32,
    pub number: u32,
    pub pixel_size: f32,
}


pub fn shot_history_commit(
    history: &mut Vec<Vec<ShotAnnotation>>,
    index: &mut usize,
    next: Vec<ShotAnnotation>,
) {
    if history.get(*index) == Some(&next) {
        return;
    }
    history.truncate(*index + 1);
    history.push(next);
    while history.len() > 100 {
        history.remove(0);
    }
    *index = history.len() - 1;
}


pub fn shot_color_valid(color: &str) -> bool {
    let bytes = color.as_bytes();
    if bytes.len() == 7
        && bytes[0] == b'#'
        && bytes[1..]
            .iter()
            .all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(b))
    {
        return true;
    }
    let inner = match color.strip_prefix("rgba(").and_then(|s| s.strip_suffix(')')) {
        Some(v) => v,
        None => return false,
    };
    let parts: Vec<&str> = inner.split(',').collect();
    if parts.len() != 4 {
        return false;
    }
    for p in &parts[..3] {
        if p.is_empty() || p.len() > 3 || !p.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        if p.parse::<i32>().map(|v| v > 255).unwrap_or(true) {
            return false;
        }
    }
    let a = parts[3];
    if a == "0" || a == "1" {
        return true;
    }
    if let Some(frac) = a.strip_prefix("0.") {
        return (1..=2).contains(&frac.len()) && frac.bytes().all(|b| b.is_ascii_digit());
    }
    if let Some(frac) = a.strip_prefix("1.") {
        return (1..=2).contains(&frac.len()) && frac.bytes().all(|b| b == b'0');
    }
    false
}

pub fn shot_rgb_hex(r: u8, g: u8, b: u8) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

pub fn shot_rgba_color(r: u8, g: u8, b: u8, a: u8) -> String {
    let alpha = (a as f64 / 255.0 * 100.0).round() / 100.0;
    let text = if (alpha - 1.0).abs() < f64::EPSILON {
        "1".to_string()
    } else if alpha == 0.0 {
        "0".to_string()
    } else {
        let s = format!("{alpha:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    };
    format!("rgba({r},{g},{b},{text})")
}

pub fn shot_source_pixel(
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

pub fn shot_loupe_scale(display_w: f32, display_h: f32) -> f32 {
    (1.0f32)
        .min((display_w - 24.0) / SHOT_LOUPE_SIZE)
        .min((display_h - 24.0) / SHOT_LOUPE_PANEL_H)
}


pub fn shot_loupe_position(point: (f32, f32), display_w: f32, display_h: f32) -> (f32, f32) {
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

pub fn shot_sample_tile(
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

pub fn shot_fit_pin_size(width: u32, height: u32) -> (u32, u32) {
    let (w, h) = (width.max(1) as f32, height.max(1) as f32);
    let scale = (1.0f32).max(120.0 / w).max(80.0 / h).min(720.0 / w).min(560.0 / h);
    (
        (w * scale).round().max(120.0) as u32,
        (h * scale).round().max(80.0) as u32,
    )
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ShotPinEdge {
    Top,
    Bottom,
    Left,
    Right,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}


pub fn shot_resize_pinned_bounds(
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
    let scale = maximum.min((1.0 + delta).max(minimum.min(maximum)));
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

pub fn shot_pin_wheel_size(
    bounds_w: f32,
    bounds_h: f32,
    img_w: u32,
    img_h: u32,
    area_w: f32,
    area_h: f32,
    scale_delta: f32,
) -> (f32, f32) {
    let (iw, ih) = (img_w.max(1) as f32, img_h.max(1) as f32);
    let current_scale = (bounds_w / iw).min(bounds_h / ih);
    let maximum_scale = (area_w / iw).min(area_h / ih);
    let minimum_scale = (80.0f32 / iw).max(60.0 / ih);
    let factor = (1.0 + scale_delta).clamp(0.5, 1.5);
    let lo = if minimum_scale <= maximum_scale {
        minimum_scale
    } else {
        (80.0f32 / iw).min(60.0 / ih)
    };
    let scale = (current_scale * factor).max(lo).min(maximum_scale.max(lo));
    (
        (iw * scale).round().max(80.0),
        (ih * scale).round().max(60.0),
    )
}

pub fn shot_move_rect(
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



pub fn shot_resize_rect(
    rect: (f32, f32, f32, f32),
    handle: &str,
    delta: (f32, f32),
    bounds: (f32, f32, f32, f32),
    centered: bool,
    aspect_ratio: Option<f32>,
) -> (f32, f32, f32, f32) {
    shot_resize_rect_with_minimum(rect, handle, delta, bounds, centered, aspect_ratio, SHOT_MIN_SELECTION)
}

pub fn shot_draw_rect(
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

pub fn shot_toolbar_position(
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

pub const SHOT_CRC_TABLE: [u32; 256] = {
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

pub fn shot_crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffffffffu32;
    for &b in data {
        crc = SHOT_CRC_TABLE[((crc ^ b as u32) & 0xff) as usize] ^ (crc >> 8);
    }
    crc ^ 0xffffffff
}



pub fn shot_png_encode(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let mut raw: Vec<u8> = Vec::with_capacity((width as usize * 4 + 1) * height as usize);
    for y in 0..height as usize {
        raw.push(0);
        let start = y * width as usize * 4;
        let end = (start + width as usize * 4).min(rgba.len());
        raw.extend_from_slice(&rgba[start..end]);
        if end - start < width as usize * 4 {
            raw.resize(raw.len() + (width as usize * 4 - (end - start)), 0);
        }
    }
    let mut zlib: Vec<u8> = vec![0x78, 0x01];
    if raw.is_empty() {
        zlib.extend_from_slice(&[1, 0, 0, 0xff, 0xff]);
    } else {
        let mut offset = 0usize;
        while offset < raw.len() {
            let take = (raw.len() - offset).min(65535);
            let last = offset + take >= raw.len();
            zlib.push(if last { 1 } else { 0 });
            zlib.extend_from_slice(&(take as u16).to_le_bytes());
            zlib.extend_from_slice(&(!(take as u16)).to_le_bytes());
            zlib.extend_from_slice(&raw[offset..offset + take]);
            offset += take;
        }
    }
    zlib.extend_from_slice(&shot_adler32(&raw).to_be_bytes());
    let mut out: Vec<u8> = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut ihdr: Vec<u8> = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    shot_png_chunk(&mut out, b"IHDR", &ihdr);
    shot_png_chunk(&mut out, b"IDAT", &zlib);
    shot_png_chunk(&mut out, b"IEND", &[]);
    out
}






pub fn shot_composite_frame(
    frame_rgba: &[u8],
    w: u32,
    h: u32,
    annotations: &[ShotAnnotation],
) -> Vec<u8> {
    let mut buf = frame_rgba.to_vec();
    buf.resize((w as usize * h as usize * 4).max(buf.len()), 0);
    for ann in annotations {
        let alpha = ann.opacity.clamp(0.0, 1.0);
        let stroke = shot_parse_hex(&ann.stroke);
        match ann.kind {
            ShotTool::Rect | ShotTool::Ellipse => {
                let (x, y, aw, ah) = (ann.left, ann.top, ann.width.max(0.0), ann.height.max(0.0));
                if ann.kind == ShotTool::Rect {
                    if let Some(fill) = &ann.fill {
                        let fc = shot_parse_hex(fill);
                        let x0 = x.floor() as i32;
                        let y0 = y.floor() as i32;
                        let x1 = (x + aw).ceil() as i32;
                        let y1 = (y + ah).ceil() as i32;
                        for py in y0..y1 {
                            for px in x0..x1 {
                                shot_blend(&mut buf, w, h, px, py, fc, 0.2 * alpha);
                            }
                        }
                    }
                    let sw = ann.stroke_width;
                    shot_stroke_segment(&mut buf, w, h, (x, y), (x + aw, y), sw, stroke, alpha);
                    shot_stroke_segment(&mut buf, w, h, (x + aw, y), (x + aw, y + ah), sw, stroke, alpha);
                    shot_stroke_segment(&mut buf, w, h, (x + aw, y + ah), (x, y + ah), sw, stroke, alpha);
                    shot_stroke_segment(&mut buf, w, h, (x, y + ah), (x, y), sw, stroke, alpha);
                } else {
                    let cx = x + aw / 2.0;
                    let cy = y + ah / 2.0;
                    let rx = (aw / 2.0).max(0.5);
                    let ry = (ah / 2.0).max(0.5);
                    if ann.fill.is_some() {
                        let fc = shot_parse_hex(ann.fill.as_deref().unwrap_or("#000000"));
                        let x0 = x.floor() as i32;
                        let y0 = y.floor() as i32;
                        let x1 = (x + aw).ceil() as i32;
                        let y1 = (y + ah).ceil() as i32;
                        for py in y0..y1 {
                            for px in x0..x1 {
                                let dx = (px as f32 + 0.5 - cx) / rx;
                                let dy = (py as f32 + 0.5 - cy) / ry;
                                if dx * dx + dy * dy <= 1.0 {
                                    shot_blend(&mut buf, w, h, px, py, fc, 0.2 * alpha);
                                }
                            }
                        }
                    }
                    let steps = (((rx.max(ry)) * 4.0).ceil() as usize).clamp(16, 2048);
                    let mut prev: Option<(f32, f32)> = None;
                    for i in 0..=steps {
                        let t = i as f32 / steps as f32 * std::f32::consts::TAU;
                        let p = (cx + rx * t.cos(), cy + ry * t.sin());
                        if let Some(q) = prev {
                            shot_stroke_segment(&mut buf, w, h, q, p, ann.stroke_width, stroke, alpha);
                        }
                        prev = Some(p);
                    }
                }
            }
            ShotTool::Line => {
                shot_stroke_segment(
                    &mut buf,
                    w,
                    h,
                    (ann.x1, ann.y1),
                    (ann.x2, ann.y2),
                    ann.stroke_width,
                    stroke,
                    alpha,
                );
            }
            ShotTool::Arrow => {
                shot_stroke_segment(
                    &mut buf,
                    w,
                    h,
                    ann.start,
                    ann.end,
                    ann.stroke_width,
                    stroke,
                    alpha,
                );
                let head = if ann.head_size > 0.0 {
                    ann.head_size
                } else {
                    (ann.stroke_width * 4.0).max(10.0)
                };
                let heading = (ann.end.1 - ann.start.1).atan2(ann.end.0 - ann.start.0);
                let a1 = heading - std::f32::consts::PI / 6.0;
                let a2 = heading + std::f32::consts::PI / 6.0;
                let f1 = (ann.end.0 - head * a1.cos(), ann.end.1 - head * a1.sin());
                let f2 = (ann.end.0 - head * a2.cos(), ann.end.1 - head * a2.sin());
                shot_stroke_segment(&mut buf, w, h, ann.end, f1, ann.stroke_width, stroke, alpha);
                shot_stroke_segment(&mut buf, w, h, ann.end, f2, ann.stroke_width, stroke, alpha);
            }
            ShotTool::Pen => {
                if ann.points.len() == 1 {
                    shot_stamp_disc(
                        &mut buf,
                        w,
                        h,
                        ann.points[0].0,
                        ann.points[0].1,
                        (ann.stroke_width / 2.0).max(0.4),
                        stroke,
                        alpha,
                    );
                }
                for pair in ann.points.windows(2) {
                    shot_stroke_segment(
                        &mut buf,
                        w,
                        h,
                        pair[0],
                        pair[1],
                        ann.stroke_width,
                        stroke,
                        alpha,
                    );
                }
            }
            ShotTool::Mosaic => {
                let p = ann.pixel_size.max(1.0) as i32;
                let x0 = ann.left.floor() as i32;
                let y0 = ann.top.floor() as i32;
                let x1 = (ann.left + ann.width).ceil() as i32;
                let y1 = (ann.top + ann.height).ceil() as i32;
                let mut by = y0.div_euclid(p) * p;
                while by < y1 {
                    let mut bx = x0.div_euclid(p) * p;
                    while bx < x1 {
                        let (mut sr, mut sg, mut sb, mut cnt) = (0u64, 0u64, 0u64, 0u64);
                        for py in by..(by + p).min(h as i32) {
                            if py < 0 {
                                continue;
                            }
                            for px in bx..(bx + p).min(w as i32) {
                                if px < 0 {
                                    continue;
                                }
                                let i = ((py as u32 * w + px as u32) * 4) as usize;
                                if i + 2 < frame_rgba.len() {
                                    sr += frame_rgba[i] as u64;
                                    sg += frame_rgba[i + 1] as u64;
                                    sb += frame_rgba[i + 2] as u64;
                                    cnt += 1;
                                }
                            }
                        }
                        if cnt > 0 {
                            let avg = (
                                (sr / cnt) as u8,
                                (sg / cnt) as u8,
                                (sb / cnt) as u8,
                            );
                            for py in by.max(y0)..(by + p).min(y1) {
                                for px in bx.max(x0)..(bx + p).min(x1) {
                                    shot_blend(&mut buf, w, h, px, py, avg, alpha);
                                }
                            }
                        }
                        bx += p;
                    }
                    by += p;
                }
            }
            ShotTool::Number => {
                let fill_hex = ann.fill.clone().unwrap_or_else(|| ann.stroke.clone());
                let key = fill_hex.to_lowercase();
                let bg = SHOT_NUMBER_BG
                    .iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, v)| *v)
                    .unwrap_or(&fill_hex)
                    .to_string();
                let bgc = shot_parse_hex(&bg);
                let d = ann.font_size * 1.7;
                shot_stamp_disc(&mut buf, w, h, ann.left, ann.top, d / 2.0, bgc, alpha);
                let label = ann.number.to_string();
                let s = ann.font_size / 7.0;
                let tw = label.chars().count() as f32 * 6.0 * s - s;
                shot_draw_text_block(
                    &mut buf,
                    w,
                    h,
                    ann.left - tw / 2.0,
                    ann.top - ann.font_size / 2.0,
                    &label,
                    s,
                    (255, 255, 255),
                );
            }
            ShotTool::Text => {
                let scale = (ann.font_size / 7.0).max(0.5);
                shot_draw_text_block(
                    &mut buf,
                    w,
                    h,
                    ann.left,
                    ann.top,
                    &ann.text,
                    scale,
                    stroke,
                );
            }
            ShotTool::Select => {}
        }
    }
    buf
}

pub fn shot_export_png(
    frame_rgba: &[u8],
    w: u32,
    h: u32,
    selection: (f32, f32, f32, f32),
    annotations: &[ShotAnnotation],
) -> (Vec<u8>, u32, u32) {
    let composite = shot_composite_frame(frame_rgba, w, h, annotations);
    let out_w = (selection.2.round() as i32).max(1);
    let out_h = (selection.3.round() as i32).max(1);
    let sx = selection.0.round() as i32;
    let sy = selection.1.round() as i32;
    let mut cropped: Vec<u8> = vec![0; (out_w * out_h * 4) as usize];
    for y in 0..out_h {
        for x in 0..out_w {
            let fx = sx + x;
            let fy = sy + y;
            if fx >= 0 && fy >= 0 && (fx as u32) < w && (fy as u32) < h {
                let si = ((fy as u32 * w + fx as u32) * 4) as usize;
                let di = ((y * out_w + x) * 4) as usize;
                if si + 3 < composite.len() && di + 3 < cropped.len() {
                    cropped[di..di + 4].copy_from_slice(&composite[si..si + 4]);
                }
            }
        }
    }
    let png = shot_png_encode(out_w as u32, out_h as u32, &cropped);
    (png, out_w as u32, out_h as u32)
}

pub fn shot_suggested_filename() -> String {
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

pub struct ShotFrameState {
    pub rgba: Vec<u8>,
    pub w: u32,
    pub h: u32,
    pub scale: f32,
    pub png_path: PathBuf,
    pub preview_path: PathBuf,
}

#[derive(Clone, Debug)]
pub struct ShotWindowCandidate {
    pub id: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

pub fn shot_candidates_for_frame(
    windows: &[(usize, i32, i32, i32, i32)],
    origin: (i32, i32),
    frame_w: u32,
    frame_h: u32,
    scale: f32,
) -> Vec<ShotWindowCandidate> {
    let scale = if scale > 0.0 { scale } else { 1.0 };
    let mut out = Vec::new();
    for (id, wx, wy, ww, wh) in windows.iter().take(2000) {
        let x = (*wx).max(origin.0);
        let y = (*wy).max(origin.1);
        let right = (*wx + ww).min(origin.0 + frame_w as i32);
        let bottom = (*wy + wh).min(origin.1 + frame_h as i32);
        if right - x < 8 || bottom - y < 8 {
            continue;
        }
        let pw = (right - x) as f32 / scale;
        let ph = (bottom - y) as f32 / scale;
        if pw < 8.0 || ph < 8.0 {
            continue;
        }
        out.push(ShotWindowCandidate {
            id: id.to_string(),
            x: (x - origin.0) as f32 / scale,
            y: (y - origin.1) as f32 / scale,
            width: pw,
            height: ph,
        });
    }
    out
}

pub fn shot_candidate_at_point(
    candidates: &[ShotWindowCandidate],
    point: (f32, f32),
) -> Option<ShotWindowCandidate> {
    candidates
        .iter()
        .find(|c| {
            point.0 >= c.x && point.1 >= c.y && point.0 <= c.x + c.width && point.1 <= c.y + c.height
        })
        .cloned()
}

pub fn shot_source_rect_pt(rect: (f32, f32, f32, f32), scale: f32) -> (f32, f32, f32, f32) {
    (
        (rect.0 * scale).round(),
        (rect.1 * scale).round(),
        (rect.2 * scale).round().max(1.0),
        (rect.3 * scale).round().max(1.0),
    )
}

pub fn sheet_dismiss_threshold(panel_h: f32) -> f32 {
    let h = if panel_h > 0.0 { panel_h } else { 320.0 };
    120.0f32.min(h * 0.25)
}

pub fn sheet_release_velocity(velocity: f32, idle_ms: f32) -> f32 {
    if idle_ms >= 80.0 {
        0.0
    } else {
        velocity * (1.0 - idle_ms / 80.0)
    }
}

pub fn sheet_should_close(offset: f32, release_velocity: f32, panel_h: f32) -> bool {
    offset > sheet_dismiss_threshold(panel_h) || release_velocity > 0.5
}

pub fn mobile_topbar_status(
    has_approval: bool,
    has_question: bool,
    running: bool,
    failed: bool,
    unread: bool,
) -> &'static str {
    if has_approval {
        "awaiting-approval"
    } else if has_question {
        "awaiting-question"
    } else if running {
        "running"
    } else if failed {
        "aborted"
    } else if unread {
        "unread"
    } else {
        "idle"
    }
}

#[cfg(windows)]
pub fn shot_list_top_windows() -> Vec<(usize, i32, i32, i32, i32)> {
    let mut out: Vec<(usize, i32, i32, i32, i32)> = Vec::new();
    unsafe {
        hk_ffi::EnumWindows(
            Some(hk_ffi::shot_enum_cb),
            &mut out as *mut Vec<(usize, i32, i32, i32, i32)> as isize,
        );
    }
    out
}


#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ShotAction {
    Add,
    Copy,
    Save,
    Pin,
}

pub struct ShotDrawing {
    pub ann: ShotAnnotation,
    pub start: (f32, f32),
}

pub fn shot_color_hsla(hex: &str, alpha: f32) -> Hsla {
    let (r, g, b) = shot_parse_hex(hex);
    let (r, g, b) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if (max - min).abs() < f32::EPSILON {
        return hsla(0.0, 0.0, l, alpha);
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if max == r {
        (((g - b) / d) % 6.0 + 6.0) % 6.0
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    hsla(h / 6.0, s, l, alpha)
}

pub fn shot_fill_quad(bounds: Bounds<Pixels>, color: Hsla) -> PaintQuad {
    PaintQuad {
        bounds,
        corner_radii: Corners::all(px(0.0)),
        background: color.into(),
        border_widths: Edges::all(px(0.0)),
        border_color: hsla(0.0, 0.0, 0.0, 0.0),
        border_style: BorderStyle::default(),
    }
}
