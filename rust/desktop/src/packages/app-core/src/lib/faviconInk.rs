//! Port of packages/app-core/src/lib/faviconInk.ts.

use std::collections::{HashMap, VecDeque};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FaviconInk {
    Dark,
    Light,
}

const SAMPLE_SIZE: usize = 32;
const CLEAR_ALPHA: u32 = 26;
const INK_ALPHA: u32 = 128;
const MIN_CLEAR_SHARE: f64 = 0.1;
const MAX_CHROMATIC_SHARE: f64 = 0.05;
const MIN_TONE_SHARE: f64 = 0.8;
const MAX_OPPOSITE_SHARE: f64 = 0.02;
const DARK_LUMINANCE: f64 = 0.08;
const LIGHT_LUMINANCE: f64 = 0.7;
const MIN_CHROMA: f64 = 26.0;
const MIN_SATURATION: f64 = 0.35;
const CACHE_LIMIT: usize = 256;

fn channel(value: f64) -> f64 {
    let c = value / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn luminance(r: f64, g: f64, b: f64) -> f64 {
    0.2126 * channel(r) + 0.7152 * channel(g) + 0.0722 * channel(b)
}

pub fn classify_favicon_pixels(rgba: &[u8]) -> Option<FaviconInk> {
    let pixels = (rgba.len() / 4) as f64;
    let mut clear = 0usize;
    let mut ink = 0usize;
    let mut chromatic = 0usize;
    let mut dark = 0usize;
    let mut light = 0usize;
    let mut i = 0usize;
    while i + 3 < rgba.len() {
        let alpha = rgba[i + 3] as u32;
        if alpha < CLEAR_ALPHA {
            clear += 1;
            i += 4;
            continue;
        }
        if alpha < INK_ALPHA {
            i += 4;
            continue;
        }
        ink += 1;
        let r = rgba[i] as f64;
        let g = rgba[i + 1] as f64;
        let b = rgba[i + 2] as f64;
        let max = r.max(g).max(b);
        let chroma = max - r.min(g).min(b);
        if chroma > MIN_CHROMA && chroma / max > MIN_SATURATION {
            chromatic += 1;
        }
        let tone = luminance(r, g, b);
        if tone < DARK_LUMINANCE {
            dark += 1;
        } else if tone > LIGHT_LUMINANCE {
            light += 1;
        }
        i += 4;
    }
    if ink == 0 || clear as f64 / pixels < MIN_CLEAR_SHARE {
        return None;
    }
    let chromatic_share = chromatic as f64 / ink as f64;
    if chromatic_share > MAX_CHROMATIC_SHARE {
        return None;
    }
    let dark_share = dark as f64 / ink as f64;
    let light_share = light as f64 / ink as f64;
    if dark_share >= MIN_TONE_SHARE && light_share <= MAX_OPPOSITE_SHARE {
        return Some(FaviconInk::Dark);
    }
    if light_share >= MIN_TONE_SHARE && dark_share <= MAX_OPPOSITE_SHARE {
        return Some(FaviconInk::Light);
    }
    None
}

fn find_case_insensitive(haystack: &str, needle: &str) -> bool {
    haystack.to_ascii_lowercase().contains(&needle.to_ascii_lowercase())
}

fn is_base64_header(header: &str) -> bool {
    let Some(pos) = header.rfind(';') else {
        return false;
    };
    let mut rest = &header[pos + 1..];
    while let Some(stripped) = rest.strip_prefix(char::is_whitespace) {
        rest = stripped;
    }
    rest.eq_ignore_ascii_case("base64")
}

fn decode_base64(input: &str) -> Option<Vec<u8>> {
    let cleaned: Vec<u8> = input
        .bytes()
        .filter(|b| !matches!(b, b' ' | b'\t' | b'\r' | b'\n' | 0x0c))
        .collect();
    if cleaned.len() % 4 == 1 {
        return None;
    }
    let value = |b: u8| -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    };
    let mut out = Vec::new();
    let mut buffer: u32 = 0;
    let mut bits = 0u32;
    let mut padding = 0usize;
    for &byte in &cleaned {
        if byte == b'=' {
            padding += 1;
            continue;
        }
        if padding > 0 {
            return None;
        }
        let v = value(byte)? as u32;
        buffer = (buffer << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buffer >> bits) & 0xff) as u8);
        }
    }
    if cleaned.len() % 4 == 2 && bits != 4 {
        return None;
    }
    if cleaned.len() % 4 == 3 && bits != 2 {
        return None;
    }
    Some(out)
}

fn decode_uri_component(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?;
            let value = u8::from_str_radix(hex, 16).ok()?;
            out.push(value);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

pub fn adapts_to_color_scheme(src: &str) -> bool {
    let lower = src.to_ascii_lowercase();
    if !lower.starts_with("data:image/svg+xml;") && !lower.starts_with("data:image/svg+xml,") {
        return false;
    }
    let Some(comma) = src.find(',') else {
        return false;
    };
    let header = &src[..comma];
    let body = &src[comma + 1..];
    let markup = if is_base64_header(header) {
        match decode_base64(body) {
            Some(bytes) => String::from_utf8_lossy(&bytes).to_string(),
            None => return true,
        }
    } else {
        match decode_uri_component(body) {
            Some(text) => text,
            None => return true,
        }
    };
    find_case_insensitive(&markup, "prefers-color-scheme")
}

pub fn is_inline_image_src(src: &str) -> bool {
    let prefix = "data:image/";
    src.len() >= prefix.len() && src[..prefix.len()].eq_ignore_ascii_case(prefix)
}

#[derive(Debug, Default, Clone)]
pub struct FaviconInkCache {
    verdicts: HashMap<String, Option<FaviconInk>>,
    order: VecDeque<String>,
}

impl FaviconInkCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn known_favicon_ink(&self, src: &str) -> Option<Option<FaviconInk>> {
        self.verdicts.get(src).copied()
    }

    pub fn read_favicon_ink(
        &mut self,
        src: &str,
        sample: impl FnOnce() -> Option<FaviconInk>,
    ) -> Option<FaviconInk> {
        if let Some(known) = self.verdicts.get(src) {
            return *known;
        }
        let ink = if is_inline_image_src(src) && !adapts_to_color_scheme(src) {
            sample()
        } else {
            None
        };
        if self.verdicts.len() >= CACHE_LIMIT {
            if let Some(oldest) = self.order.pop_front() {
                self.verdicts.remove(&oldest);
            }
        }
        self.verdicts.insert(src.to_string(), ink);
        self.order.push_back(src.to_string());
        ink
    }
}

#[allow(dead_code)]
const _SAMPLE_SIZE: usize = SAMPLE_SIZE;

#[cfg(test)]
mod tests {
    use super::*;

    fn pixels(rows: &[[u8; 4]]) -> Vec<u8> {
        rows.iter().flat_map(|p| p.iter().copied()).collect()
    }

    #[core::prelude::v1::test]
    fn classifies_dark_and_light_inks_with_clear_share() {
        let mut rows = vec![[255u8, 255, 255, 0]; 20];
        rows.extend(vec![[0u8, 0, 0, 255]; 80]);
        assert_eq!(classify_favicon_pixels(&pixels(&rows)), Some(FaviconInk::Dark));

        let mut light_rows = vec![[255u8, 255, 255, 0]; 20];
        light_rows.extend(vec![[255u8, 255, 255, 255]; 80]);
        assert_eq!(classify_favicon_pixels(&pixels(&light_rows)), Some(FaviconInk::Light));

        let mostly_opaque = pixels(&vec![[0u8, 0, 0, 255]; 100]);
        assert_eq!(classify_favicon_pixels(&mostly_opaque), None);
        let chromatic = pixels(
            &[[255u8, 0, 0, 0]; 20]
                .into_iter()
                .chain(vec![[255u8, 0, 0, 255]; 80])
                .collect::<Vec<_>>(),
        );
        assert_eq!(classify_favicon_pixels(&chromatic), None);
    }

    #[core::prelude::v1::test]
    fn detects_color_scheme_adaptation_in_svg_data_urls() {
        assert!(adapts_to_color_scheme(
            "data:image/svg+xml,%3Cstyle%3E@media(prefers-color-scheme:dark)%7B%7D%3C/style%3E"
        ));
        assert!(adapts_to_color_scheme(
            "data:image/svg+xml;base64,PHN0eWxlPkBtZWRpYShwcmVmZXJzLWNvbG9yLXNjaGVtZTpkYXJrKXt9PC9zdHlsZT4="
        ));
        assert!(!adapts_to_color_scheme("data:image/svg+xml,%3Csvg%3E%3C/svg%3E"));
        assert!(adapts_to_color_scheme("data:image/svg+xml,%E0%A4%A"));
        assert!(!adapts_to_color_scheme("https://example.com/icon.svg"));
    }

    #[core::prelude::v1::test]
    fn caches_verdicts_and_never_samples_adaptive_svgs() {
        let mut cache = FaviconInkCache::new();
        let src = "data:image/png;base64,AAAA";
        assert_eq!(cache.known_favicon_ink(src), None);
        let first = cache.read_favicon_ink(src, || Some(FaviconInk::Dark));
        assert_eq!(first, Some(FaviconInk::Dark));
        assert_eq!(cache.known_favicon_ink(src), Some(Some(FaviconInk::Dark)));
        let cached = cache.read_favicon_ink(src, || panic!("must not resample"));
        assert_eq!(cached, Some(FaviconInk::Dark));

        let adaptive = "data:image/svg+xml,%3Csvg%20prefers-color-scheme%3E";
        assert_eq!(cache.read_favicon_ink(adaptive, || panic!("must not sample")), None);
        assert_eq!(cache.known_favicon_ink(adaptive), Some(None));
    }
}