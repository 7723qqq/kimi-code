//! Port of `apps/desktop/src/main/screenshot/screenshot-fake-frame.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "apps/desktop/src/main/screenshot/screenshot-fake-frame.ts";
pub const TS_LINES: usize = 69;
pub const PNG_SIGNATURE: [u8; 8] = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];

fn crc32(buf: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for n in 0..256u32 {
        let mut c = n;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xedb88320 ^ (c >> 1) } else { c >> 1 };
        }
        table[n as usize] = c;
    }
    let mut crc = 0xffffffffu32;
    for &byte in buf {
        crc = table[((crc ^ byte as u32) & 0xff) as usize] ^ (crc >> 8);
    }
    crc ^ 0xffffffff
}

fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(12 + data.len());
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc_input = Vec::with_capacity(4 + data.len());
    crc_input.extend_from_slice(kind);
    crc_input.extend_from_slice(data);
    out.extend_from_slice(&crc32(&crc_input).to_be_bytes());
    out
}

fn adler32(data: &[u8]) -> u32 {
    let mut a = 1u32;
    let mut b = 0u32;
    for &byte in data {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

pub fn zlib_store(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    let mut offset = 0usize;
    if data.is_empty() {
        out.push(1);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0xffffu16.to_le_bytes());
    }
    while offset < data.len() {
        let end = (offset + 65535).min(data.len());
        let block = &data[offset..end];
        let last = end == data.len();
        out.push(if last { 1 } else { 0 });
        let len = block.len() as u16;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(block);
        offset = end;
    }
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

pub fn gradient_frame_png(
    width: usize,
    height: usize,
    top: [u8; 3],
    bottom: [u8; 3],
) -> Vec<u8> {
    let stride = width * 3 + 1;
    let mut rows = vec![0u8; stride * height];
    for y in 0..height {
        let t = if height <= 1 { 0.0 } else { y as f64 / (height - 1) as f64 };
        let channel = |i: usize| -> u8 { (top[i] as f64 + (bottom[i] as f64 - top[i] as f64) * t).round().clamp(0.0, 255.0) as u8 };
        let (r, g, b) = (channel(0), channel(1), channel(2));
        let row_start = y * stride;
        rows[row_start] = 0;
        for x in 0..width {
            let cell = row_start + 1 + x * 3;
            rows[cell] = r;
            rows[cell + 1] = g;
            rows[cell + 2] = b;
        }
    }
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&(width as u32).to_be_bytes());
    ihdr.extend_from_slice(&(height as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    let mut out = Vec::new();
    out.extend_from_slice(&PNG_SIGNATURE);
    out.extend_from_slice(&chunk(b"IHDR", &ihdr));
    out.extend_from_slice(&chunk(b"IDAT", &zlib_store(&rows)));
    out.extend_from_slice(&chunk(b"IEND", &[]));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn writes_valid_png_chunks_and_gradient_rows() {
        assert_eq!(crc32(b"123456789"), 0xcbf43926);
        let png = gradient_frame_png(2, 2, [0, 0, 0], [255, 255, 255]);
        assert_eq!(&png[..8], &PNG_SIGNATURE);
        assert_eq!(u32::from_be_bytes(png[8..12].try_into().unwrap()) as usize, 13);
        assert_eq!(&png[12..16], b"IHDR");
        assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), 2);
        assert_eq!(u32::from_be_bytes(png[20..24].try_into().unwrap()), 2);
        let iend = &png[png.len() - 12..];
        assert_eq!(u32::from_be_bytes(iend[..4].try_into().unwrap()), 0);
        assert_eq!(&iend[4..8], b"IEND");
        let stored = zlib_store(b"hello");
        assert_eq!(&stored[..2], &[0x78, 0x01]);
        assert_eq!(adler32(b"Wikipedia"), 0x11e60398);
    }
}