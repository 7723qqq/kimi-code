//! Port of `apps/desktop/src/main/browser/browser-receipt-image.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::HashMap;

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-receipt-image.ts";
pub const TS_LINES: usize = 160;

pub const TS_FUNCTIONS: &[&str] = &["cropReceiptBitmap"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("ReceiptRect", "interface"),
    ("ReceiptCropJob", "interface"),
    ("ReceiptBitmap", "interface"),
    ("cropReceiptBitmap", "function"),
];

pub fn dispatch_receipt_crop_message(
    job: crate::apps::desktop::src::main::browser::browser_receipt_worker::ReceiptCropJob,
    crop: &dyn Fn(&crate::apps::desktop::src::main::browser::browser_receipt_worker::ReceiptCropJob) -> Result<Option<crate::apps::desktop::src::main::browser::browser_receipt_worker::ReceiptCropBitmap>, String>,
) -> crate::apps::desktop::src::main::browser::browser_receipt_worker::ReceiptWorkerReply {
    crate::apps::desktop::src::main::browser::browser_receipt_worker::handle_receipt_crop_message(job, crop)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReceiptRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ReceiptViewport {
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReceiptCropJob {
    pub data: String,
    pub viewport: ReceiptViewport,
    pub crop: ReceiptRect,
    pub max_width: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReceiptBitmap {
    pub width: f64,
    pub height: f64,
    pub bgra: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PngImage {
    pub width: usize,
    pub height: usize,
    pub channels: usize,
    pub pixels: Vec<u8>,
}

const SIGNATURE: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

fn read_u32_be(data: &[u8], offset: usize) -> usize {
    ((data[offset] as usize) << 24)
        | ((data[offset + 1] as usize) << 16)
        | ((data[offset + 2] as usize) << 8)
        | (data[offset + 3] as usize)
}

struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    bit_buf: u32,
    bit_count: u32,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        BitReader {
            data,
            pos: 0,
            bit_buf: 0,
            bit_count: 0,
        }
    }

    fn read_bits(&mut self, count: u32) -> Option<u32> {
        if count == 0 {
            return Some(0);
        }
        while self.bit_count < count {
            let byte = *self.data.get(self.pos)? as u32;
            self.pos += 1;
            self.bit_buf |= byte << self.bit_count;
            self.bit_count += 8;
        }
        let mask = if count >= 32 { u32::MAX } else { (1u32 << count) - 1 };
        let value = self.bit_buf & mask;
        self.bit_buf >>= count;
        self.bit_count -= count;
        Some(value)
    }

    fn align_byte(&mut self) {
        self.bit_buf = 0;
        self.bit_count = 0;
    }
}

struct Huffman {
    table: HashMap<(u8, u16), u16>,
    max_len: u8,
}

impl Huffman {
    fn from_lengths(lengths: &[u8]) -> Option<Self> {
        let mut counts = [0u32; 16];
        for &len in lengths {
            if len > 15 {
                return None;
            }
            if len > 0 {
                counts[len as usize] += 1;
            }
        }
        let mut next_code = [0u32; 16];
        let mut code = 0u32;
        for bits in 1..=15usize {
            code = (code + counts[bits - 1]) << 1;
            next_code[bits] = code;
        }
        let mut table = HashMap::new();
        let mut max_len = 0u8;
        for (symbol, &len) in lengths.iter().enumerate() {
            if len == 0 {
                continue;
            }
            let len_usize = len as usize;
            let assigned = next_code[len_usize];
            if assigned >= (1u32 << len_usize) {
                return None;
            }
            next_code[len_usize] += 1;
            table.insert((len, assigned as u16), symbol as u16);
            max_len = max_len.max(len);
        }
        Some(Huffman { table, max_len })
    }

    fn decode(&self, reader: &mut BitReader<'_>) -> Option<u16> {
        let mut code = 0u16;
        for len in 1..=self.max_len {
            let bit = reader.read_bits(1)? as u16;
            code = (code << 1) | bit;
            if let Some(&symbol) = self.table.get(&(len, code)) {
                return Some(symbol);
            }
        }
        None
    }
}

const LENGTH_BASE: [usize; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
    131, 163, 195, 227, 258,
];
const LENGTH_EXTRA: [u32; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [usize; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u32; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
const CODE_LENGTH_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

fn inflate_codes(
    reader: &mut BitReader<'_>,
    lit: &Huffman,
    dist: &Huffman,
    out: &mut Vec<u8>,
) -> Option<()> {
    loop {
        let symbol = lit.decode(reader)?;
        if symbol < 256 {
            out.push(symbol as u8);
        } else if symbol == 256 {
            return Some(());
        } else if symbol <= 285 {
            let index = (symbol - 257) as usize;
            let extra = reader.read_bits(LENGTH_EXTRA[index])? as usize;
            let length = LENGTH_BASE[index] + extra;
            let dist_symbol = dist.decode(reader)? as usize;
            if dist_symbol >= 30 {
                return None;
            }
            let dist_extra = reader.read_bits(DIST_EXTRA[dist_symbol])? as usize;
            let distance = DIST_BASE[dist_symbol] + dist_extra;
            if distance == 0 || distance > out.len() {
                return None;
            }
            for _ in 0..length {
                let byte = out[out.len() - distance];
                out.push(byte);
            }
        } else {
            return None;
        }
    }
}

fn fixed_tables() -> (Huffman, Huffman) {
    let mut lit_lengths = [0u8; 288];
    for (symbol, len) in lit_lengths.iter_mut().enumerate() {
        *len = if symbol <= 143 {
            8
        } else if symbol <= 255 {
            9
        } else if symbol <= 279 {
            7
        } else {
            8
        };
    }
    let dist_lengths = [5u8; 32];
    (
        Huffman::from_lengths(&lit_lengths).unwrap(),
        Huffman::from_lengths(&dist_lengths).unwrap(),
    )
}

fn dynamic_tables(reader: &mut BitReader<'_>) -> Option<(Huffman, Huffman)> {
    let hlit = reader.read_bits(5)? as usize + 257;
    let hdist = reader.read_bits(5)? as usize + 1;
    let hclen = reader.read_bits(4)? as usize + 4;
    let mut cl_lengths = [0u8; 19];
    for i in 0..hclen {
        cl_lengths[CODE_LENGTH_ORDER[i]] = reader.read_bits(3)? as u8;
    }
    let cl_huffman = Huffman::from_lengths(&cl_lengths)?;
    let total = hlit + hdist;
    let mut lengths = vec![0u8; total];
    let mut index = 0usize;
    while index < total {
        let symbol = cl_huffman.decode(reader)?;
        match symbol {
            0..=15 => {
                lengths[index] = symbol as u8;
                index += 1;
            }
            16 => {
                if index == 0 {
                    return None;
                }
                let previous = lengths[index - 1];
                let repeat = reader.read_bits(2)? as usize + 3;
                if index + repeat > total {
                    return None;
                }
                for _ in 0..repeat {
                    lengths[index] = previous;
                    index += 1;
                }
            }
            17 => {
                let repeat = reader.read_bits(3)? as usize + 3;
                if index + repeat > total {
                    return None;
                }
                index += repeat;
            }
            18 => {
                let repeat = reader.read_bits(7)? as usize + 11;
                if index + repeat > total {
                    return None;
                }
                index += repeat;
            }
            _ => return None,
        }
    }
    if lengths[256] == 0 {
        return None;
    }
    let lit = Huffman::from_lengths(&lengths[..hlit])?;
    let dist = Huffman::from_lengths(&lengths[hlit..])?;
    Some((lit, dist))
}

fn inflate_zlib(data: &[u8]) -> Option<Vec<u8>> {
    if data.len() < 2 {
        return None;
    }
    let cmf = data[0] as u16;
    let flg = data[1] as u16;
    if (cmf & 0x0f) != 8 || (cmf >> 4) > 7 {
        return None;
    }
    if ((cmf << 8) | flg) % 31 != 0 {
        return None;
    }
    let mut start = 2usize;
    if flg & 0x20 != 0 {
        start += 4;
        if data.len() < start {
            return None;
        }
    }
    let mut reader = BitReader::new(&data[start..]);
    let mut out: Vec<u8> = Vec::new();
    loop {
        let final_block = reader.read_bits(1)? == 1;
        let block_type = reader.read_bits(2)?;
        match block_type {
            0 => {
                reader.align_byte();
                let len = reader.read_bits(16)? as usize;
                let nlen = reader.read_bits(16)? as u16;
                if (len as u16) != !nlen {
                    return None;
                }
                for _ in 0..len {
                    out.push(reader.read_bits(8)? as u8);
                }
            }
            1 => {
                let (lit, dist) = fixed_tables();
                inflate_codes(&mut reader, &lit, &dist, &mut out)?;
            }
            2 => {
                let (lit, dist) = dynamic_tables(&mut reader)?;
                inflate_codes(&mut reader, &lit, &dist, &mut out)?;
            }
            _ => return None,
        }
        if final_block {
            break;
        }
    }
    Some(out)
}

fn decode_base64(data: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    for byte in data.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            _ => continue,
        } as u32;
        acc = (acc << 6) | value;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 0xff) as u8);
        }
    }
    out
}

fn read_png(data: &[u8]) -> Option<PngImage> {
    if data.len() < 33 || data.get(0..8)? != SIGNATURE {
        return None;
    }
    let mut width = 0usize;
    let mut height = 0usize;
    let mut channels = 0usize;
    let mut parts: Vec<&[u8]> = Vec::new();
    let mut offset = 8usize;
    while offset + 8 <= data.len() {
        let length = read_u32_be(data, offset);
        let chunk_type = data.get(offset + 4..offset + 8)?;
        let body_start = offset + 8;
        let body_end = body_start.checked_add(length)?;
        let body = data.get(body_start..body_end)?;
        if body.len() != length {
            return None;
        }
        if chunk_type == b"IHDR" {
            if length < 13
                || body[8] != 8
                || body[10] != 0
                || body[11] != 0
                || body[12] != 0
            {
                return None;
            }
            width = read_u32_be(body, 0);
            height = read_u32_be(body, 4);
            channels = match body[9] {
                2 => 3,
                6 => 4,
                _ => 0,
            };
            if channels == 0 {
                return None;
            }
        } else if chunk_type == b"IDAT" {
            parts.push(body);
        } else if chunk_type == b"IEND" {
            break;
        }
        offset = offset.checked_add(12)?.checked_add(length)?;
    }
    if width == 0 || height == 0 || parts.is_empty() {
        return None;
    }
    let mut compressed = Vec::new();
    for part in parts {
        compressed.extend_from_slice(part);
    }
    let pixels = inflate_zlib(&compressed)?;
    let expected = (width.checked_mul(channels)? + 1).checked_mul(height)?;
    if pixels.len() < expected {
        return None;
    }
    Some(PngImage {
        width,
        height,
        channels,
        pixels,
    })
}

fn paeth(left: i32, above: i32, corner: i32) -> i32 {
    let to_left = (above - corner).abs();
    let to_up = (left - corner).abs();
    let to_corner = (left + above - 2 * corner).abs();
    if to_left <= to_up && to_left <= to_corner {
        left
    } else if to_up <= to_corner {
        above
    } else {
        corner
    }
}

fn unfilter(image: &mut PngImage, rows: usize) -> bool {
    let channels = image.channels;
    let width = image.width;
    let stride = width * channels + 1;
    if rows > image.height || stride == 0 {
        return false;
    }
    for y in 0..rows {
        let row = y * stride + 1;
        let end = row + stride - 1;
        if end > image.pixels.len() {
            return false;
        }
        let filter = image.pixels[row - 1];
        let up_offset = if y > 0 { stride } else { 0 };
        match filter {
            0 => continue,
            1 => {
                for i in (row + channels)..end {
                    image.pixels[i] = image.pixels[i].wrapping_add(image.pixels[i - channels]);
                }
            }
            2 => {
                if y > 0 {
                    for i in row..end {
                        image.pixels[i] = image.pixels[i].wrapping_add(image.pixels[i - up_offset]);
                    }
                }
            }
            3 => {
                for i in row..end {
                    let left = if i >= row + channels {
                        image.pixels[i - channels] as i32
                    } else {
                        0
                    };
                    let above = if y > 0 {
                        image.pixels[i - up_offset] as i32
                    } else {
                        0
                    };
                    image.pixels[i] =
                        image.pixels[i].wrapping_add(((left + above) >> 1) as u8);
                }
            }
            4 => {
                for i in row..end {
                    let has_left = i >= row + channels;
                    let left = if has_left { image.pixels[i - channels] as i32 } else { 0 };
                    let above = if y > 0 { image.pixels[i - up_offset] as i32 } else { 0 };
                    let corner = if has_left && y > 0 {
                        image.pixels[i - up_offset - channels] as i32
                    } else {
                        0
                    };
                    let predictor = paeth(left, above, corner);
                    image.pixels[i] = image.pixels[i].wrapping_add(predictor as u8);
                }
            }
            _ => return false,
        }
    }
    true
}

fn spans(source: usize, target: usize) -> Vec<Vec<(usize, f64)>> {
    if target == 0 {
        return Vec::new();
    }
    let scale = source as f64 / target as f64;
    let mut out = Vec::with_capacity(target);
    for index in 0..target {
        let start = index as f64 * scale;
        let end = start + scale;
        let mut taps: Vec<(usize, f64)> = Vec::new();
        let mut at = start.floor() as i64;
        let limit = source.min(end.ceil() as usize) as i64;
        while at < limit {
            let at_f = at as f64;
            let weight = (end.min(at_f + 1.0) - start.max(at_f)) / scale;
            if at >= 0 {
                taps.push((at as usize, weight));
            }
            at += 1;
        }
        out.push(taps);
    }
    out
}

fn js_round(value: f64) -> f64 {
    (value + 0.5).floor()
}

pub fn crop_receipt_bitmap(job: &ReceiptCropJob) -> Option<ReceiptBitmap> {
    let data = decode_base64(&job.data);
    let mut image = read_png(&data)?;
    let scale_x = image.width as f64 / job.viewport.width;
    let scale_y = image.height as f64 / job.viewport.height;
    if !(scale_x > 0.0) || !((scale_x / scale_y - 1.0).abs() <= 0.02) {
        return None;
    }
    let crop = &job.crop;
    let left_f = (crop.x * scale_x).floor().max(0.0);
    let top_f = (crop.y * scale_y).floor().max(0.0);
    let right_f = ((crop.x + crop.width) * scale_x)
        .ceil()
        .min(image.width as f64);
    let bottom_f = ((crop.y + crop.height) * scale_y)
        .ceil()
        .min(image.height as f64);
    if !(right_f > left_f) || !(bottom_f > top_f) {
        return None;
    }
    let left = left_f as usize;
    let top = top_f as usize;
    let right = right_f as usize;
    let bottom = bottom_f as usize;
    if right <= left || bottom <= top || !unfilter(&mut image, bottom) {
        return None;
    }
    let source_width = right - left;
    let source_height = bottom - top;
    let width_f = job.max_width.min(source_width as f64);
    if !(width_f > 0.0) {
        return None;
    }
    let width = width_f.floor() as usize;
    if width == 0 {
        return None;
    }
    let height_f = if width_f == source_width as f64 {
        source_height as f64
    } else {
        js_round(source_height as f64 * width_f / source_width as f64).max(1.0)
    };
    let height = height_f as usize;
    let pixels = &image.pixels;
    let channels = image.channels;
    let stride = image.width * channels + 1;
    let columns = spans(source_width, width);
    let rows = spans(source_height, height);
    let mut horizontal = vec![0f32; source_height * width * 3];
    for y in 0..source_height {
        let row = (top + y) * stride + 1;
        for x in 0..width {
            let mut red = 0.0f64;
            let mut green = 0.0f64;
            let mut blue = 0.0f64;
            for &(at, weight) in &columns[x] {
                let i = row + (left + at) * channels;
                red += pixels[i] as f64 * weight;
                green += pixels[i + 1] as f64 * weight;
                blue += pixels[i + 2] as f64 * weight;
            }
            let o = (y * width + x) * 3;
            horizontal[o] = red as f32;
            horizontal[o + 1] = green as f32;
            horizontal[o + 2] = blue as f32;
        }
    }
    let mut bgra = vec![0u8; width * height * 4];
    for y in 0..height {
        for x in 0..width {
            let mut red = 0.0f64;
            let mut green = 0.0f64;
            let mut blue = 0.0f64;
            for &(at, weight) in &rows[y] {
                let i = (at * width + x) * 3;
                red += horizontal[i] as f64 * weight;
                green += horizontal[i + 1] as f64 * weight;
                blue += horizontal[i + 2] as f64 * weight;
            }
            let o = (y * width + x) * 4;
            bgra[o] = (js_round(blue) as i64 & 255) as u8;
            bgra[o + 1] = (js_round(green) as i64 & 255) as u8;
            bgra[o + 2] = (js_round(red) as i64 & 255) as u8;
            bgra[o + 3] = 255;
        }
    }
    Some(ReceiptBitmap {
        width: width as f64,
        height: height as f64,
        bgra,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zlib_stored(raw: &[u8]) -> Vec<u8> {
        let mut out = vec![0x78, 0x01, 0x01];
        let len = raw.len() as u16;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(raw);
        out.extend_from_slice(&[0, 0, 0, 0]);
        out
    }

    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]) {
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        out.extend_from_slice(&[0, 0, 0, 0]);
    }

    fn base64_encode(data: &[u8]) -> String {
        const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in data.chunks(3) {
            let b0 = chunk[0] as u32;
            let b1 = *chunk.get(1).unwrap_or(&0) as u32;
            let b2 = *chunk.get(2).unwrap_or(&0) as u32;
            let triple = (b0 << 16) | (b1 << 8) | b2;
            out.push(ALPHABET[((triple >> 18) & 63) as usize] as char);
            out.push(ALPHABET[((triple >> 12) & 63) as usize] as char);
            if chunk.len() > 1 {
                out.push(ALPHABET[((triple >> 6) & 63) as usize] as char);
            } else {
                out.push('=');
            }
            if chunk.len() > 2 {
                out.push(ALPHABET[(triple & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
        out
    }

    fn make_png(width: u32, height: u32, rows: &[Vec<u8>]) -> String {
        let mut png = Vec::new();
        png.extend_from_slice(&SIGNATURE);
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&width.to_be_bytes());
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
        chunk(&mut png, b"IHDR", &ihdr);
        let mut raw = Vec::new();
        for row in rows {
            raw.push(0);
            raw.extend_from_slice(row);
        }
        chunk(&mut png, b"IDAT", &zlib_stored(&raw));
        chunk(&mut png, b"IEND", &[]);
        base64_encode(&png)
    }

    #[test]
    fn crops_and_downscales_rgb_png() {
        let data = make_png(2, 1, &[vec![255, 0, 0, 0, 255, 0]]);
        let job = ReceiptCropJob {
            data,
            viewport: ReceiptViewport { width: 2.0, height: 1.0 },
            crop: ReceiptRect { x: 0.0, y: 0.0, width: 2.0, height: 1.0 },
            max_width: 2.0,
        };
        let bitmap = crop_receipt_bitmap(&job).unwrap();
        assert_eq!(bitmap.width, 2.0);
        assert_eq!(bitmap.height, 1.0);
        assert_eq!(bitmap.bgra, vec![0, 0, 255, 255, 0, 255, 0, 255]);

        let down = ReceiptCropJob { max_width: 1.0, ..job.clone() };
        let bitmap = crop_receipt_bitmap(&down).unwrap();
        assert_eq!((bitmap.width, bitmap.height), (1.0, 1.0));
        assert_eq!(bitmap.bgra, vec![0, 128, 128, 255]);

        let single = ReceiptCropJob {
            crop: ReceiptRect { x: 1.0, y: 0.0, width: 1.0, height: 1.0 },
            max_width: 1.0,
            ..job.clone()
        };
        let bitmap = crop_receipt_bitmap(&single).unwrap();
        assert_eq!(bitmap.bgra, vec![0, 255, 0, 255]);

        let bad_viewport = ReceiptCropJob {
            viewport: ReceiptViewport { width: 2.0, height: 2.0 },
            ..job
        };
        assert!(crop_receipt_bitmap(&bad_viewport).is_none());
    }

    #[test]
    fn decodes_zlib_stored_base64_and_filters() {
        assert_eq!(decode_base64("YQ=="), vec![b'a']);
        let a = [1u8, 2, 3, 4, 5];
        assert_eq!(decode_base64(&base64_encode(&a)), a);
        // PNG with filter 1 (Sub): row bytes encoded as deltas.
        let mut png = Vec::new();
        png.extend_from_slice(&SIGNATURE);
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&1u32.to_be_bytes());
        ihdr.extend_from_slice(&1u32.to_be_bytes());
        ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
        chunk(&mut png, b"IHDR", &ihdr);
        chunk(&mut png, b"IDAT", &zlib_stored(&[1, 10, 20, 30]));
        chunk(&mut png, b"IEND", &[]);
        let job = ReceiptCropJob {
            data: base64_encode(&png),
            viewport: ReceiptViewport { width: 1.0, height: 1.0 },
            crop: ReceiptRect { x: 0.0, y: 0.0, width: 1.0, height: 1.0 },
            max_width: 1.0,
        };
        let bitmap = crop_receipt_bitmap(&job).unwrap();
        assert_eq!(bitmap.bgra, vec![30, 20, 10, 255]);
    }
}