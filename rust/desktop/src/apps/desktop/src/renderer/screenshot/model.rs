//! Screenshot overlay, pin window and PNG export (apps/desktop/src/renderer/screenshot).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::api::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;

pub const SHOT_MIN_SELECTION: f32 = 8.0;
pub const SHOT_LOUPE_ZOOM: f32 = 8.0;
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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ShotTool {
    Select,
    Rect,
    Ellipse,
    Line,
    Arrow,
    Pen,
    Text,
    Number,
    Mosaic,
}

impl ShotTool {
    pub fn key_name(self) -> &'static str {
        match self {
            ShotTool::Select => "shot.tool.select",
            ShotTool::Rect => "shot.tool.rect",
            ShotTool::Ellipse => "shot.tool.ellipse",
            ShotTool::Line => "shot.tool.line",
            ShotTool::Arrow => "shot.tool.arrow",
            ShotTool::Pen => "shot.tool.pen",
            ShotTool::Text => "shot.tool.text",
            ShotTool::Number => "shot.tool.number",
            ShotTool::Mosaic => "shot.tool.mosaic",
        }
    }
    fn binding(self) -> char {
        match self {
            ShotTool::Select => 'v',
            ShotTool::Rect => 'r',
            ShotTool::Ellipse => 'o',
            ShotTool::Line => 'l',
            ShotTool::Arrow => 'a',
            ShotTool::Pen => 'p',
            ShotTool::Text => 't',
            ShotTool::Number => 'n',
            ShotTool::Mosaic => 'm',
        }
    }
    fn from_binding(c: char) -> Option<ShotTool> {
        Some(match c {
            'v' => ShotTool::Select,
            'r' => ShotTool::Rect,
            'o' => ShotTool::Ellipse,
            'l' => ShotTool::Line,
            'a' => ShotTool::Arrow,
            'p' => ShotTool::Pen,
            't' => ShotTool::Text,
            'n' => ShotTool::Number,
            'm' => ShotTool::Mosaic,
            _ => return None,
        })
    }
    fn is_shape(self) -> bool {
        matches!(self, ShotTool::Rect | ShotTool::Ellipse)
    }
}




impl ShotAnnotation {
    pub fn base(id: u64, kind: ShotTool, style: &ShotStyle) -> ShotAnnotation {
        ShotAnnotation {
            id,
            kind,
            left: 0.0,
            top: 0.0,
            width: 0.0,
            height: 0.0,
            stroke: style.color.to_string(),
            fill: None,
            stroke_width: style.width,
            opacity: 1.0,
            x1: 0.0,
            y1: 0.0,
            x2: 0.0,
            y2: 0.0,
            start: (0.0, 0.0),
            end: (0.0, 0.0),
            head_size: 0.0,
            points: Vec::new(),
            text: String::new(),
            font_size: style.font_size,
            number: 0,
            pixel_size: style.pixel_size,
        }
    }
    pub fn translate(&mut self, dx: f32, dy: f32) {
        self.left += dx;
        self.top += dy;
        self.x1 += dx;
        self.y1 += dy;
        self.x2 += dx;
        self.y2 += dy;
        self.start.0 += dx;
        self.start.1 += dy;
        self.end.0 += dx;
        self.end.1 += dy;
        for p in &mut self.points {
            p.0 += dx;
            p.1 += dy;
        }
    }
    pub fn bbox(&self) -> (f32, f32, f32, f32) {
        match self.kind {
            ShotTool::Line => (
                self.x1.min(self.x2),
                self.y1.min(self.y2),
                (self.x2 - self.x1).abs().max(1.0),
                (self.y2 - self.y1).abs().max(1.0),
            ),
            ShotTool::Arrow => (
                self.start.0.min(self.end.0),
                self.start.1.min(self.end.1),
                (self.end.0 - self.start.0).abs().max(1.0),
                (self.end.1 - self.start.1).abs().max(1.0),
            ),
            ShotTool::Pen => {
                if self.points.is_empty() {
                    (self.left, self.top, 1.0, 1.0)
                } else {
                    let mut minx = f32::MAX;
                    let mut miny = f32::MAX;
                    let mut maxx = f32::MIN;
                    let mut maxy = f32::MIN;
                    for p in &self.points {
                        minx = minx.min(p.0);
                        miny = miny.min(p.1);
                        maxx = maxx.max(p.0);
                        maxy = maxy.max(p.1);
                    }
                    (minx, miny, (maxx - minx).max(1.0), (maxy - miny).max(1.0))
                }
            }
            ShotTool::Number => {
                let d = self.font_size * 1.7;
                (self.left - d / 2.0, self.top - d / 2.0, d, d)
            }
            ShotTool::Text => {
                let w = self
                    .text
                    .chars()
                    .map(|c| if c == '\n' { 0.0 } else { self.font_size * 0.62 })
                    .sum::<f32>()
                    .max(self.font_size * 2.0);
                let lines = self.text.split('\n').count().max(1) as f32;
                (self.left, self.top, w, lines * self.font_size * 1.2)
            }
            _ => (self.left, self.top, self.width.max(1.0), self.height.max(1.0)),
        }
    }
}


pub fn shot_parse_hex(color: &str) -> (u8, u8, u8) {
    let h = color.trim_start_matches('#');
    if h.len() == 6 {
        if let (Ok(r), Ok(g), Ok(b)) = (
            u8::from_str_radix(&h[0..2], 16),
            u8::from_str_radix(&h[2..4], 16),
            u8::from_str_radix(&h[4..6], 16),
        ) {
            return (r, g, b);
        }
    }
    (255, 59, 48)
}











pub fn shot_pin_edge_at(x: f32, y: f32, width: f32, height: f32) -> Option<ShotPinEdge> {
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





pub fn shot_resize_rect_with_minimum(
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


pub fn shot_adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(5552) {
        for &x in chunk {
            a += x as u32;
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}

pub fn shot_png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc_data = Vec::with_capacity(4 + data.len());
    crc_data.extend_from_slice(kind);
    crc_data.extend_from_slice(data);
    out.extend_from_slice(&shot_crc32(&crc_data).to_be_bytes());
}


pub fn shot_blend(buf: &mut [u8], w: u32, h: u32, x: i32, y: i32, color: (u8, u8, u8), alpha: f32) {
    if x < 0 || y < 0 || x as u32 >= w || y as u32 >= h {
        return;
    }
    let i = ((y as u32 * w + x as u32) * 4) as usize;
    if i + 3 >= buf.len() {
        return;
    }
    let a = alpha.clamp(0.0, 1.0);
    buf[i] = (color.0 as f32 * a + buf[i] as f32 * (1.0 - a)).round() as u8;
    buf[i + 1] = (color.1 as f32 * a + buf[i + 1] as f32 * (1.0 - a)).round() as u8;
    buf[i + 2] = (color.2 as f32 * a + buf[i + 2] as f32 * (1.0 - a)).round() as u8;
    buf[i + 3] = 255;
}

pub fn shot_stamp_disc(
    buf: &mut [u8],
    w: u32,
    h: u32,
    cx: f32,
    cy: f32,
    r: f32,
    color: (u8, u8, u8),
    alpha: f32,
) {
    let r = r.max(0.35);
    let x0 = (cx - r - 1.0).floor() as i32;
    let x1 = (cx + r + 1.0).ceil() as i32;
    let y0 = (cy - r - 1.0).floor() as i32;
    let y1 = (cy + r + 1.0).ceil() as i32;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            if dx * dx + dy * dy <= r * r {
                shot_blend(buf, w, h, x, y, color, alpha);
            }
        }
    }
}

pub fn shot_stroke_segment(
    buf: &mut [u8],
    w: u32,
    h: u32,
    a: (f32, f32),
    b: (f32, f32),
    width: f32,
    color: (u8, u8, u8),
    alpha: f32,
) {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let len = (dx * dx + dy * dy).sqrt();
    let steps = ((len * 2.0).ceil() as i32).max(1);
    let r = (width / 2.0).max(0.4);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        shot_stamp_disc(buf, w, h, a.0 + dx * t, a.1 + dy * t, r, color, alpha);
    }
}

pub fn shot_glyph(c: char) -> &'static str {
    match c {
        ' ' => "00000/00000/00000/00000/00000/00000/00000",
        '!' => "00100/00100/00100/00100/00100/00000/00100",
        '"' => "01010/01010/01010/00000/00000/00000/00000",
        '#' => "01010/01010/11111/01010/11111/01010/01010",
        '$' => "00100/01111/10100/01110/00101/11110/00100",
        '%' => "11001/11010/00010/00100/01000/01011/10011",
        '&' => "01100/10010/10100/01000/10101/10010/01101",
        '\'' => "00100/00100/01000/00000/00000/00000/00000",
        '(' => "00010/00100/01000/01000/01000/00100/00010",
        ')' => "01000/00100/00010/00010/00010/00100/01000",
        '*' => "00000/10101/01110/11111/01110/10101/00000",
        '+' => "00000/00100/00100/11111/00100/00100/00000",
        ',' => "00000/00000/00000/00000/01100/00100/01000",
        '-' => "00000/00000/00000/11111/00000/00000/00000",
        '.' => "00000/00000/00000/00000/00000/01100/01100",
        '/' => "00001/00010/00010/00100/01000/01000/10000",
        '0' => "01110/10001/10011/10101/11001/10001/01110",
        '1' => "00100/01100/00100/00100/00100/00100/01110",
        '2' => "01110/10001/00001/00010/00100/01000/11111",
        '3' => "11111/00010/00100/00010/00001/10001/01110",
        '4' => "00010/00110/01010/10010/11111/00010/00010",
        '5' => "11111/10000/11110/00001/00001/10001/01110",
        '6' => "00110/01000/10000/11110/10001/10001/01110",
        '7' => "11111/00001/00010/00100/01000/01000/01000",
        '8' => "01110/10001/10001/01110/10001/10001/01110",
        '9' => "01110/10001/10001/01111/00001/00010/01100",
        ':' => "00000/01100/01100/00000/01100/01100/00000",
        ';' => "00000/01100/01100/00000/01100/00100/01000",
        '<' => "00010/00100/01000/10000/01000/00100/00010",
        '=' => "00000/00000/11111/00000/11111/00000/00000",
        '>' => "01000/00100/00010/00001/00010/00100/01000",
        '?' => "01110/10001/00001/00110/00100/00000/00100",
        '@' => "01110/10001/10111/10101/10110/10000/01110",
        'A' => "01110/10001/10001/11111/10001/10001/10001",
        'B' => "11110/10001/10001/11110/10001/10001/11110",
        'C' => "01110/10001/10000/10000/10000/10001/01110",
        'D' => "11100/10010/10001/10001/10001/10010/11100",
        'E' => "11111/10000/10000/11110/10000/10000/11111",
        'F' => "11111/10000/10000/11110/10000/10000/10000",
        'G' => "01110/10001/10000/10111/10001/10001/01111",
        'H' => "10001/10001/10001/11111/10001/10001/10001",
        'I' => "01110/00100/00100/00100/00100/00100/01110",
        'J' => "00111/00010/00010/00010/00010/10010/01100",
        'K' => "10001/10010/10100/11000/10100/10010/10001",
        'L' => "10000/10000/10000/10000/10000/10000/11111",
        'M' => "10001/11011/10101/10101/10001/10001/10001",
        'N' => "10001/11001/10101/10011/10001/10001/10001",
        'O' => "01110/10001/10001/10001/10001/10001/01110",
        'P' => "11110/10001/10001/11110/10000/10000/10000",
        'Q' => "01110/10001/10001/10001/10101/10010/01101",
        'R' => "11110/10001/10001/11110/10100/10010/10001",
        'S' => "01111/10000/10000/01110/00001/00001/11110",
        'T' => "11111/00100/00100/00100/00100/00100/00100",
        'U' => "10001/10001/10001/10001/10001/10001/01110",
        'V' => "10001/10001/10001/10001/10001/01010/00100",
        'W' => "10001/10001/10001/10101/10101/10101/01010",
        'X' => "10001/01010/00100/00100/00100/01010/10001",
        'Y' => "10001/10001/01010/00100/00100/00100/00100",
        'Z' => "11111/00001/00010/00100/01000/10000/11111",
        '[' => "01110/01000/01000/01000/01000/01000/01110",
        '\\' => "10000/10000/01000/00100/00010/00001/00001",
        ']' => "01110/00010/00010/00010/00010/00010/01110",
        '^' => "00100/01010/10001/00000/00000/00000/00000",
        '_' => "00000/00000/00000/00000/00000/00000/11111",
        '`' => "00100/00100/00010/00000/00000/00000/00000",
        'a' => "00000/00000/01110/00001/01111/10001/01111",
        'b' => "10000/10000/11110/10001/10001/10001/11110",
        'c' => "00000/00000/01110/10000/10000/10001/01110",
        'd' => "00001/00001/01111/10001/10001/10001/01111",
        'e' => "00000/00000/01110/11111/10000/01110/00000",
        'f' => "00110/01001/01000/11110/01000/01000/01000",
        'g' => "00000/01111/10001/10001/01111/00001/01110",
        'h' => "10000/10000/11110/10001/10001/10001/10001",
        'i' => "00100/00000/01100/00100/00100/00100/01110",
        'j' => "00010/00000/00110/00010/00010/10010/01100",
        'k' => "10000/10000/10010/10100/11000/10100/10010",
        'l' => "01100/00100/00100/00100/00100/00100/01110",
        'm' => "00000/00000/11010/10101/10101/10101/10101",
        'n' => "00000/00000/11110/10001/10001/10001/10001",
        'o' => "00000/00000/01110/10001/10001/10001/01110",
        'p' => "00000/00000/11110/10001/11110/10000/10000",
        'q' => "00000/00000/01111/10001/01111/00001/00001",
        'r' => "00000/00000/10110/11001/10000/10000/10000",
        's' => "00000/00000/01111/10000/01110/00001/11110",
        't' => "01000/01000/11100/01000/01000/01001/00110",
        'u' => "00000/00000/10001/10001/10001/10011/01101",
        'v' => "00000/00000/10001/10001/10001/01010/00100",
        'w' => "00000/00000/10001/10101/10101/10101/01010",
        'x' => "00000/00000/10001/01010/00100/01010/10001",
        'y' => "00000/00000/10001/10001/01111/00001/01110",
        'z' => "00000/00000/11111/00010/00100/01000/11111",
        '{' => "00110/01000/01000/11100/01000/01000/00110",
        '|' => "00100/00100/00100/00100/00100/00100/00100",
        '}' => "01100/00010/00010/00111/00010/00010/01100",
        '~' => "00000/00000/01001/10110/00000/00000/00000",
        _ => "11111/10001/10001/10001/10001/10001/11111",
    }
}

pub fn shot_draw_text_block(
    buf: &mut [u8],
    w: u32,
    h: u32,
    origin_x: f32,
    origin_y: f32,
    text: &str,
    scale: f32,
    color: (u8, u8, u8),
) {
    let s = scale.max(0.5);
    let cell = s.ceil() as i32;
    let mut cx = origin_x;
    let mut cy = origin_y;
    for ch in text.chars() {
        if ch == '\n' {
            cx = origin_x;
            cy += 8.0 * s;
            continue;
        }
        let glyph = shot_glyph(ch);
        for (row, bits) in glyph.split('/').enumerate() {
            for (col, bit) in bits.chars().enumerate() {
                if bit != '1' {
                    continue;
                }
                let bx = cx + col as f32 * s;
                let by = cy + row as f32 * s;
                for yy in 0..cell {
                    for xx in 0..cell {
                        shot_blend(
                            buf,
                            w,
                            h,
                            bx as i32 + xx,
                            by as i32 + yy,
                            color,
                            1.0,
                        );
                    }
                }
            }
        }
        cx += 6.0 * s;
    }
}














#[cfg(not(windows))]
pub fn shot_list_top_windows() -> Vec<(usize, i32, i32, i32, i32)> {
    Vec::new()
}





mod shot_pin_ffi {
    use std::ffi::c_void;
    type Hwnd = *mut c_void;
    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(class_name: *const u16, window_name: *const u16) -> Hwnd;
        fn SetWindowPos(hwnd: Hwnd, insert_after: Hwnd, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    }
    pub fn set_bounds_by_title(title: &str, x: i32, y: i32, w: i32, h: i32) {
        let wide: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
        let hwnd = unsafe { FindWindowW(std::ptr::null(), wide.as_ptr()) };
        if hwnd.is_null() {
            return;
        }
        const SWP_NOZORDER: u32 = 0x0004;
        const SWP_NOACTIVATE: u32 = 0x0010;
        let _ = unsafe { SetWindowPos(hwnd, std::ptr::null_mut(), x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE) };
    }
}

pub fn shot_pin_cursor(edge: Option<ShotPinEdge>) -> CursorStyle {
    match edge {
        None => CursorStyle::OpenHand,
        Some(ShotPinEdge::Top) | Some(ShotPinEdge::Bottom) => CursorStyle::ResizeUpDown,
        Some(ShotPinEdge::Left) | Some(ShotPinEdge::Right) => CursorStyle::ResizeLeftRight,
        Some(ShotPinEdge::TopLeft) | Some(ShotPinEdge::BottomRight) => CursorStyle::ResizeUpLeftDownRight,
        Some(ShotPinEdge::TopRight) | Some(ShotPinEdge::BottomLeft) => CursorStyle::ResizeUpRightDownLeft,
    }
}

pub struct PinView {
    title: String,
    img_path: PathBuf,
    png: Arc<Vec<u8>>,
    img_w: u32,
    img_h: u32,
    locale: Locale,
    opacity: f32,
    menu: Option<(f32, f32)>,
    opacity_open: bool,
    hint: Option<String>,
    drag: Option<(Option<ShotPinEdge>, (f32, f32))>,
    moved: bool,
    hover_edge: Option<ShotPinEdge>,
    close_hover: bool,
    title_set: bool,
}

impl PinView {
    pub fn new(title: String, img_path: PathBuf, png: Vec<u8>, img_w: u32, img_h: u32, locale: Locale) -> Self {
        Self {
            title,
            img_path,
            png: Arc::new(png),
            img_w,
            img_h,
            locale,
            opacity: 1.0,
            menu: None,
            opacity_open: false,
            hint: None,
            drag: None,
            moved: false,
            hover_edge: None,
            close_hover: false,
            title_set: false,
        }
    }

    fn set_bounds(&self, window: &Window, x: f32, y: f32, w: f32, h: f32) {
        let _ = window;
        shot_pin_ffi::set_bounds_by_title(&self.title, x.round() as i32, y.round() as i32, w.round() as i32, h.round() as i32);
    }

}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PinMenuAction {
    CopyImage,
    SaveAs,
    OpacityToggle,
    ClickThrough,
    ClosePin,
}

impl PinMenuAction {
    fn label(self) -> &'static str {
        match self {
            PinMenuAction::CopyImage => "copy",
            PinMenuAction::SaveAs => "save-as",
            PinMenuAction::OpacityToggle => "opacity",
            PinMenuAction::ClickThrough => "click-through",
            PinMenuAction::ClosePin => "close",
        }
    }
}

impl Drop for PinView {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.img_path);
    }
}

impl Render for PinView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.title_set {
            window.set_window_title(&self.title);
            self.title_set = true;
        }
        let locale = self.locale;
        let vp = window.viewport_size();
        let (vw, vh) = (f32::from(vp.width), f32::from(vp.height));
        let cursor_edge = match &self.drag {
            Some((edge, _)) => *edge,
            None => self.hover_edge,
        };
        let mut root = div()
            .id("pin-root")
            .relative()
            .size_full()
            .bg(hsla(0.0, 0.0, 1.0, 1.0))
            .opacity(self.opacity)
            .cursor(shot_pin_cursor(cursor_edge))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                    if this.menu.is_some() {
                        this.menu = None;
                        cx.notify();
                        return;
                    }
                    if ev.click_count >= 2 && !this.moved {
                        window.remove_window();
                        return;
                    }
                    let pos = (f32::from(ev.position.x), f32::from(ev.position.y));
                    let vp = window.viewport_size();
                    this.drag = Some((
                        shot_pin_edge_at(pos.0, pos.1, f32::from(vp.width), f32::from(vp.height)),
                        pos,
                    ));
                    this.moved = false;
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _ev: &MouseUpEvent, _window, cx| {
                    this.drag = None;
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, window, cx| {
                let pos = (f32::from(ev.position.x), f32::from(ev.position.y));
                let vp = window.viewport_size();
                let (vw, vh) = (f32::from(vp.width), f32::from(vp.height));
                this.hover_edge = shot_pin_edge_at(pos.0, pos.1, vw, vh);
                let close_now = pos.0 >= vw - 44.0 && pos.1 <= 44.0;
                let mut changed = close_now != this.close_hover;
                this.close_hover = close_now;
                if let Some((edge, last)) = this.drag {
                    let dx = (pos.0 - last.0).clamp(-10000.0, 10000.0);
                    let dy = (pos.1 - last.1).clamp(-10000.0, 10000.0);
                    if this.moved || (dx * dx + dy * dy).sqrt() >= 3.0 {
                        this.moved = true;
                        changed = true;
                        this.drag = Some((edge, pos));
                        let b = window.bounds();
                        let (bx, by, bw, bh) = (
                            f32::from(b.origin.x),
                            f32::from(b.origin.y),
                            f32::from(b.size.width),
                            f32::from(b.size.height),
                        );
                        match edge {
                            None => this.set_bounds(window, bx + dx, by + dy, bw, bh),
                            Some(e) => {
                                let area = cx
                                    .displays()
                                    .first()
                                    .map(|d| {
                                        let db = d.bounds();
                                        (
                                            f32::from(db.origin.x) as i32,
                                            f32::from(db.origin.y) as i32,
                                            f32::from(db.size.width) as i32,
                                            f32::from(db.size.height) as i32,
                                        )
                                    })
                                    .unwrap_or((0, 0, 1920, 1080));
                                let nb = shot_resize_pinned_bounds(
                                    (bx.round() as i32, by.round() as i32, bw.round() as i32, bh.round() as i32),
                                    area,
                                    e,
                                    dx,
                                    dy,
                                );
                                this.set_bounds(window, nb.0 as f32, nb.1 as f32, nb.2 as f32, nb.3 as f32);
                            }
                        }
                    }
                }
                if changed {
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, ev: &MouseDownEvent, _window, cx| {
                    this.menu = Some((f32::from(ev.position.x), f32::from(ev.position.y)));
                    this.opacity_open = false;
                    this.hint = None;
                    cx.notify();
                }),
            )
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, window, cx| {
                cx.stop_propagation();
                let delta_y = match ev.delta {
                    ScrollDelta::Lines(p) => p.y,
                    ScrollDelta::Pixels(p) => f32::from(p.y),
                };
                let scale_delta = if delta_y < 0.0 { 0.1 } else { -0.1 };
                let b = window.bounds();
                let (bw, bh) = (f32::from(b.size.width), f32::from(b.size.height));
                let (aw, ah) = cx
                    .displays()
                    .first()
                    .map(|d| {
                        let s = d.bounds().size;
                        (f32::from(s.width), f32::from(s.height))
                    })
                    .unwrap_or((1920.0, 1080.0));
                let (nw, nh) = shot_pin_wheel_size(bw, bh, this.img_w, this.img_h, aw, ah, scale_delta);
                window.resize(size(px(nw), px(nh)));
                cx.notify();
            }))
            .child(
                img(self.img_path.clone())
                    .w_full()
                    .h_full()
                    .object_fit(ObjectFit::Contain),
            );
        if self.close_hover && self.menu.is_none() {
            root = root.child(
                div()
                    .id("pin-close")
                    .absolute()
                    .top(px(8.0))
                    .right(px(8.0))
                    .px(px(8.0))
                    .py(px(3.0))
                    .rounded(px(6.0))
                    .bg(hsla(0.0, 0.0, 1.0, 0.92))
                    .border(px(1.0))
                    .border_color(hsla(0.0, 0.0, 0.0, 0.25))
                    .text_size(px(13.0))
                    .text_color(hsla(0.0, 0.0, 0.1, 1.0))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_this, _ev: &MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            window.remove_window();
                        }),
                    )
                    .child("×"),
            );
        }
        if let Some((mx, my)) = self.menu {
            let png = self.png.clone();
            let mut menu = div()
                .id("pin-menu")
                .absolute()
                .left(px(mx.min((vw - 190.0).max(0.0))))
                .top(px(my.min((vh - 180.0).max(0.0))))
                .min_w(px(180.0))
                .py(px(4.0))
                .rounded(px(8.0))
                .bg(hsla(0.0, 0.0, 1.0, 0.98))
                .border(px(1.0))
                .border_color(hsla(0.0, 0.0, 0.0, 0.18))
                .text_color(hsla(0.0, 0.0, 0.1, 1.0))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_this, _ev: &MouseDownEvent, _window, cx| {
                        cx.stop_propagation();
                    }),
                );
            let item = |label: String, id: &'static str| {
                div()
                    .id(ElementId::Name(id.into()))
                    .px(px(12.0))
                    .py(px(5.0))
                    .text_size(px(12.0))
                    .cursor_default()
                    .child(label)
            };
            menu = menu.child(
                item(t(locale, "shot.pin.copy").to_string(), "pin-item-copy").on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |_this, _ev: &MouseDownEvent, _window, cx| {
                        cx.stop_propagation();
                        let image = Image::from_bytes(ImageFormat::Png, png.to_vec());
                        cx.write_to_clipboard(ClipboardItem::new_image(&image));
                        cx.notify();
                    }),
                ),
            );
            let png_after_copy = self.png.clone();
            let img_w = self.img_w;
            let img_h = self.img_h;
            let _ = (img_w, img_h);
            menu = menu.child(
                item(t(locale, "shot.pin.saveAs").to_string(), "pin-item-saveas").on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev: &MouseDownEvent, _window, cx| {
                        cx.stop_propagation();
                        let bytes = png_after_copy.clone();
                        let dir = shot_pictures_dir();
                        let rx = cx.prompt_for_new_path(&dir, Some(&shot_suggested_filename()));
                        cx.spawn(async move |weak, acx| {
                            let picked = rx.await;
                            let _ = weak.update(acx, |_this, cx| cx.notify());
                            if let Ok(Ok(Some(dest))) = picked {
                                let _ = std::fs::write(&dest, bytes.as_slice());
                            }
                        })
                        .detach();
                        this.menu = None;
                        cx.notify();
                    }),
                ),
            );
            menu = menu.child(div().ml(px(8.0)).mr(px(8.0)).my(px(3.0)).border_t(px(1.0)).border_color(hsla(0.0, 0.0, 0.0, 0.12)));
            menu = menu.child(
                item(t(locale, "shot.pin.opacity").to_string(), "pin-item-opacity").on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev: &MouseDownEvent, _window, cx| {
                        cx.stop_propagation();
                        this.opacity_open = !this.opacity_open;
                        cx.notify();
                    }),
                ),
            );
            if self.opacity_open {
                for (value, text) in [(0.25f32, "25%"), (0.5, "50%"), (0.75, "75%"), (1.0, "100%")] {
                    let checked = (self.opacity - value).abs() < 0.01;
                    let label = format!("{} {}", if checked { "●" } else { "○" }, text);
                    menu = menu.child(
                        item(label, "pin-item-opacity-value").pl(px(24.0)).on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _ev: &MouseDownEvent, _window, cx| {
                                cx.stop_propagation();
                                this.opacity = value;
                                this.menu = None;
                                this.opacity_open = false;
                                cx.notify();
                            }),
                        ),
                    );
                }
            }
            menu = menu.child(
                item(t(locale, "shot.pin.clickThrough").to_string(), "pin-item-clickthrough").on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _ev: &MouseDownEvent, _window, cx| {
                        cx.stop_propagation();
                        this.hint = Some(t(locale, "shot.pin.clickThroughHint").to_string());
                        this.menu = None;
                        cx.notify();
                    }),
                ),
            );
            menu = menu.child(div().ml(px(8.0)).mr(px(8.0)).my(px(3.0)).border_t(px(1.0)).border_color(hsla(0.0, 0.0, 0.0, 0.12)));
            menu = menu.child(
                item(t(locale, "shot.pin.close").to_string(), "pin-item-close").on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |_this, _ev: &MouseDownEvent, window, _cx| {
                        window.remove_window();
                    }),
                ),
            );
            root = root.child(menu);
        }
        if let Some(hint) = &self.hint {
            root = root.child(
                div()
                    .absolute()
                    .bottom(px(10.0))
                    .left(px(10.0))
                    .right(px(10.0))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .px(px(10.0))
                            .py(px(5.0))
                            .rounded(px(6.0))
                            .bg(hsla(0.0, 0.0, 0.0, 0.8))
                            .text_size(px(12.0))
                            .text_color(hsla(0.0, 0.0, 1.0, 1.0))
                            .child(hint.clone()),
                    ),
            );
        }
        root
    }
}



pub fn shot_stroke_polyline(window: &mut Window, pts: &[(f32, f32)], width: f32, color: Hsla, close: bool) {
    if pts.is_empty() {
        return;
    }
    let mut pb = PathBuilder::stroke(px(width.max(1.0)));
    pb.move_to(point(px(pts[0].0), px(pts[0].1)));
    for p in &pts[1..] {
        pb.line_to(point(px(p.0), px(p.1)));
    }
    if close {
        pb.close();
    }
    if let Ok(path) = pb.build() {
        window.paint_path(path, color);
    }
}


pub fn shot_dist_segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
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





pub fn run_screenshot_capture(body: &str, dest_path: &Path, args: &[String]) -> Result<PathBuf, String> {
    let script_path = kimi_home().join(format!(
        "screenshot-{}-{}.ps1",
        std::process::id(),
        random_hex16()
    ));
    std::fs::write(&script_path, body).map_err(|e| tr_fmt_named(initial_locale(), "写入截图脚本失败: {e}", &[("e", (e).to_string())]))?;
    let started_at = SystemTime::now();
    let mut cmd = Command::new("powershell");
    cmd.args([
        "-ExecutionPolicy",
        "Bypass",
        "-File",
        &script_path.to_string_lossy(),
        &dest_path.to_string_lossy(),
    ]);
    cmd.args(args);
    let result = run_command_capped(cmd, Duration::from_secs(30), 1024 * 1024);
    let _ = std::fs::remove_file(&script_path);
    let (success, _, stderr) = result.map_err(|e| tr_fmt_named(initial_locale(), "启动截图失败: {e}", &[("e", (e).to_string())]))?;
    if !success {
        return Err(tr_fmt(initial_locale(), "截图失败: {}", &[(stderr.trim()).to_string()]));
    }
    let meta = std::fs::metadata(dest_path).map_err(|e| {
        tr_fmt_named(initial_locale(), "截图未生成（{}）: {e}", &[("e", (e).to_string()), ("", (dest_path.display()).to_string())])
    })?;
    let fresh_since = started_at - Duration::from_secs(2);
    match meta.modified() {
        Ok(modified) if modified >= fresh_since => {}
        _ => return Err("截图文件不是本次生成的，已拒绝上传".to_string()),
    }
    let mut header = [0u8; 8];
    {
        use std::io::Read as _;
        let mut f = std::fs::File::open(dest_path)
            .map_err(|e| tr_fmt_named(initial_locale(), "打开截图失败: {e}", &[("e", (e).to_string())]))?;
        f.read_exact(&mut header)
            .map_err(|e| tr_fmt_named(initial_locale(), "读取截图头失败: {e}", &[("e", (e).to_string())]))?;
    }
    if header != [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a] {
        return Err("截图文件不是有效的 PNG，已拒绝上传".to_string());
    }
    Ok(dest_path.to_path_buf())
}
