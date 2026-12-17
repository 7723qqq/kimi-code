// PNG encoding for screenshots (renderer/screenshot/export.ts).

fn shot_crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffffffffu32;
    for &b in data {
        crc = SHOT_CRC_TABLE[((crc ^ b as u32) & 0xff) as usize] ^ (crc >> 8);
    }
    crc ^ 0xffffffff
}

fn shot_adler32(data: &[u8]) -> u32 {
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

fn shot_png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc_data = Vec::with_capacity(4 + data.len());
    crc_data.extend_from_slice(kind);
    crc_data.extend_from_slice(data);
    out.extend_from_slice(&shot_crc32(&crc_data).to_be_bytes());
}

fn shot_png_encode(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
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

fn shot_blend(buf: &mut [u8], w: u32, h: u32, x: i32, y: i32, color: (u8, u8, u8), alpha: f32) {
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

fn shot_stamp_disc(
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

fn shot_stroke_segment(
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

fn shot_glyph(c: char) -> &'static str {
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

fn shot_draw_text_block(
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

fn shot_composite_frame(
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

fn shot_export_png(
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
fn shot_crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffffffffu32;
    for &b in data {
        crc = SHOT_CRC_TABLE[((crc ^ b as u32) & 0xff) as usize] ^ (crc >> 8);
    }
    crc ^ 0xffffffff
}

fn shot_adler32(data: &[u8]) -> u32 {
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

fn shot_png_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc_data = Vec::with_capacity(4 + data.len());
    crc_data.extend_from_slice(kind);
    crc_data.extend_from_slice(data);
    out.extend_from_slice(&shot_crc32(&crc_data).to_be_bytes());
}

fn shot_png_encode(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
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

fn shot_blend(buf: &mut [u8], w: u32, h: u32, x: i32, y: i32, color: (u8, u8, u8), alpha: f32) {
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

fn shot_stamp_disc(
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

fn shot_stroke_segment(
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

fn shot_glyph(c: char) -> &'static str {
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

fn shot_draw_text_block(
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

fn shot_composite_frame(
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

fn shot_export_png(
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
