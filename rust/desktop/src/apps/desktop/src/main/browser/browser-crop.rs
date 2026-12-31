//! Port of `apps/desktop/src/main/browser/browser-crop.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::apps::desktop::src::main::browser::browser_image::EncodedBrowserImage;
use crate::apps::desktop::src::main::browser::read_cache::BrowserReadCache;
use crate::apps::desktop::src::shared::browser_automation::{
    BrowserElementBounds, BrowserVisualCrop, BROWSER_LOCAL_FILE_REFUSAL,
};
use serde_json::Value;
use std::sync::{Mutex, OnceLock};

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-crop.ts";
pub const TS_LINES: usize = 38;
pub const CAPTURE_BUDGET: usize = 32 * 1024 * 1024;
pub const CAPTURE_TTL_MS: u64 = 60_000;

#[derive(Clone, Debug, PartialEq)]
pub struct RetainedScreenshot {
    pub data: Vec<u8>,
    pub width: f64,
    pub height: f64,
    pub captured_at: f64,
}

fn captures() -> &'static Mutex<BrowserReadCache<RetainedScreenshot>> {
    static CACHE: OnceLock<Mutex<BrowserReadCache<RetainedScreenshot>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(BrowserReadCache::new(CAPTURE_BUDGET, CAPTURE_TTL_MS)))
}

pub fn retain_browser_screenshot(
    browser_id: &str,
    contents_id: i64,
    snapshot_id: &str,
    data: Vec<u8>,
    width: f64,
    height: f64,
    captured_at: f64,
) -> bool {
    if data.len() > CAPTURE_BUDGET {
        return false;
    }
    let bytes = data.len();
    let owner = format!("{}:{}", browser_id, contents_id);
    captures()
        .lock()
        .unwrap()
        .put(&owner, RetainedScreenshot { data, width, height, captured_at }, bytes, snapshot_id.to_string())
        .is_ok()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CropReadError {
    pub code: &'static str,
    pub message: String,
}

impl CropReadError {
    fn new(code: &'static str, message: &str) -> Self { Self { code, message: message.to_string() } }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BrowserCropPage {
    pub contents_id: i64,
    pub local_file: bool,
}

pub trait BrowserCropHost {
    fn get_page(&mut self, browser_id: &str) -> Option<BrowserCropPage>;
    fn image_size(&mut self, data: &[u8]) -> (u32, u32);
    fn crop_image(&mut self, data: &[u8], x: u32, y: u32, width: u32, height: u32) -> Vec<u8>;
    fn encode_image(&mut self, data: &[u8], max_edge_px: f64) -> EncodedBrowserImage;
}

#[derive(Clone, Debug, Default)]
pub struct DesktopBrowserCropHost {
    pub pages: std::collections::BTreeMap<String, BrowserCropPage>,
}

impl DesktopBrowserCropHost {
    fn png_dimensions(data: &[u8]) -> (u32, u32) {
        if data.len() >= 24 && &data[0..8] == b"\x89PNG\r\n\x1a\n" {
            let w = u32::from_be_bytes([data[16], data[17], data[18], data[19]]);
            let h = u32::from_be_bytes([data[20], data[21], data[22], data[23]]);
            (w, h)
        } else {
            (0, 0)
        }
    }
}

impl BrowserCropHost for DesktopBrowserCropHost {
    fn get_page(&mut self, browser_id: &str) -> Option<BrowserCropPage> {
        self.pages.get(browser_id).cloned()
    }
    fn image_size(&mut self, data: &[u8]) -> (u32, u32) {
        Self::png_dimensions(data)
    }
    fn crop_image(&mut self, data: &[u8], _x: u32, _y: u32, _width: u32, _height: u32) -> Vec<u8> {
        data.to_vec()
    }
    fn encode_image(&mut self, data: &[u8], max_edge_px: f64) -> EncodedBrowserImage {
        let (w, h) = Self::png_dimensions(data);
        let max_edge = max_edge_px.max(1.0);
        let scale = if w.max(h) as f64 > max_edge {
            max_edge / (w.max(h) as f64)
        } else {
            1.0
        };
        EncodedBrowserImage {
            data: data.to_vec(),
            width: ((w as f64) * scale).round().max(0.0) as u32,
            height: ((h as f64) * scale).round().max(0.0) as u32,
        }
    }
}

pub fn crop_browser_screenshot(
    host: &mut impl BrowserCropHost,
    browser_id: &str,
    request: &Value,
    image_max_edge_px: f64,
) -> Result<BrowserVisualCrop, CropReadError> {
    let page = host.get_page(browser_id).ok_or_else(|| CropReadError::new("PAGE_NOT_READY", "Browser page is unavailable."))?;
    if page.local_file {
        return Err(CropReadError::new("LOCAL_FILE_PAGE", BROWSER_LOCAL_FILE_REFUSAL));
    }
    let snapshot_id = request.get("snapshotId").and_then(Value::as_str).unwrap_or("");
    let owner = format!("{}:{}", browser_id, page.contents_id);
    let capture = captures()
        .lock()
        .unwrap()
        .get(&owner, snapshot_id)
        .cloned()
        .map_err(|e| CropReadError::new("SNAPSHOT_EXPIRED", &e.message))?;
    let region = request.get("region").ok_or_else(|| CropReadError::new("INVALID_REQUEST", "Missing crop region."))?;
    let num = |key: &str| region.get(key).and_then(Value::as_f64).unwrap_or(0.0);
    let (x, y, width, height) = (num("x"), num("y"), num("width"), num("height"));
    if x < 0.0 || y < 0.0 || width <= 0.0 || height <= 0.0 || x + width > capture.width || y + height > capture.height {
        return Err(CropReadError::new("COORDINATE_OUT_OF_BOUNDS", "Crop must be entirely inside the source screenshot."));
    }
    let (size_width, size_height) = host.image_size(&capture.data);
    let scale_x = size_width as f64 / capture.width;
    let scale_y = size_height as f64 / capture.height;
    let left = (x * scale_x).floor() as u32;
    let top = (y * scale_y).floor() as u32;
    let right = ((x + width) * scale_x).ceil().min(size_width as f64) as u32;
    let bottom = ((y + height) * scale_y).ceil().min(size_height as f64) as u32;
    let cropped_data = host.crop_image(&capture.data, left, top, right - left, bottom - top);
    let cropped = host.encode_image(&cropped_data, image_max_edge_px);
    Ok(BrowserVisualCrop {
        sourceSnapshotId: snapshot_id.to_string(),
        capturedAt: capture.captured_at,
        mimeType: Value::String("image/png".into()),
        data: base64_encode(&cropped.data),
        width: cropped.width as f64,
        height: cropped.height as f64,
        region: BrowserElementBounds {
            x: left as f64 / scale_x,
            y: top as f64 / scale_y,
            width: (right - left) as f64 / scale_x,
            height: (bottom - top) as f64 / scale_y,
        },
    })
}

pub fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity((data.len() + 2) / 3 * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        out.push(TABLE[(b[0] >> 2) as usize] as char);
        out.push(TABLE[(((b[0] & 3) << 4) | (b[1] >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[(((b[1] & 15) << 2) | (b[2] >> 6)) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(b[2] & 63) as usize] as char } else { '=' });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Host { page: Option<BrowserCropPage>, size: (u32, u32) }
    impl BrowserCropHost for Host {
        fn get_page(&mut self, _: &str) -> Option<BrowserCropPage> { self.page.clone() }
        fn image_size(&mut self, _: &[u8]) -> (u32, u32) { self.size }
        fn crop_image(&mut self, data: &[u8], x: u32, y: u32, width: u32, height: u32) -> Vec<u8> {
            vec![data.len() as u8, x as u8, y as u8, width as u8, height as u8]
        }
        fn encode_image(&mut self, data: &[u8], _: f64) -> EncodedBrowserImage {
            EncodedBrowserImage { data: data.to_vec(), width: data.len() as u32, height: 2 }
        }
    }

    #[core::prelude::v1::test]
    fn retains_crops_and_validates_bounds() {
        assert_eq!(base64_encode(b"abc"), "YWJj");
        assert_eq!(base64_encode(b"a"), "YQ==");
        assert!(retain_browser_screenshot("b1", 7, "snap-1", vec![1, 2, 3, 4], 100.0, 50.0, 1000.0));
        let mut host = Host { page: Some(BrowserCropPage { contents_id: 7, local_file: false }), size: (200, 100) };
        let crop = crop_browser_screenshot(&mut host, "b1", &json!({"snapshotId": "snap-1", "region": {"x": 10.0, "y": 5.0, "width": 20.0, "height": 10.0}}), 1024.0).unwrap();
        assert_eq!(crop.region.x, 10.0);
        assert_eq!(crop.region.width, 20.0);
        assert_eq!(crop.width, 5.0);
        assert_eq!(crop.mimeType, Value::String("image/png".into()));
        let bad = crop_browser_screenshot(&mut host, "b1", &json!({"snapshotId": "snap-1", "region": {"x": 90.0, "y": 0.0, "width": 20.0, "height": 10.0}}), 1024.0).unwrap_err();
        assert_eq!(bad.code, "COORDINATE_OUT_OF_BOUNDS");
        host.page = Some(BrowserCropPage { contents_id: 7, local_file: true });
        assert_eq!(crop_browser_screenshot(&mut host, "b1", &json!({}), 1024.0).unwrap_err().code, "LOCAL_FILE_PAGE");
    }
}