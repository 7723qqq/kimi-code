//! Port of `apps/desktop/src/main/browser/browser-image.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/main/browser/browser-image.ts";
pub const TS_LINES: usize = 18;

pub const TS_FUNCTIONS: &[&str] = &["encodeBrowserImage"];

pub const DEFAULT_MAX_IMAGE_EDGE_PX: f64 = 2048.0;
pub const DEFAULT_IMAGE_BYTE_BUDGET: usize = 5 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserReadError {
    pub code: &'static str,
    pub message: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ImageSize {
    pub width: u32,
    pub height: u32,
}

pub trait NativeImage {
    fn is_empty(&self) -> bool;
    fn to_png(&self) -> Vec<u8>;
    fn get_size(&self) -> ImageSize;
    fn resize(&self, width: u32, height: u32) -> Box<dyn NativeImage>;
}

#[derive(Clone, Debug, PartialEq)]
pub struct EncodedBrowserImage {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

pub fn encode_browser_image(
    original: Box<dyn NativeImage>,
    max_edge: f64,
    byte_budget: usize,
) -> Result<EncodedBrowserImage, BrowserReadError> {
    if original.is_empty() {
        return Err(BrowserReadError {
            code: "PAGE_NOT_READY",
            message: "Browser produced an empty screenshot.".into(),
        });
    }
    let mut image = original;
    let mut data = image.to_png();
    let mut size = image.get_size();
    while (size.width.max(size.height) as f64) > max_edge || data.len() > byte_budget {
        if size.width == 1 && size.height == 1 {
            return Err(BrowserReadError {
                code: "OUTPUT_LIMIT",
                message: "Screenshot exceeds the image budget.".into(),
            });
        }
        let edge_scale = max_edge / size.width.max(size.height) as f64;
        let budget_scale = if data.len() > byte_budget { 0.8 } else { 1.0 };
        let scale = edge_scale.min(budget_scale);
        let next_w = ((size.width as f64 * scale).floor() as u32).max(1);
        let next_h = ((size.height as f64 * scale).floor() as u32).max(1);
        image = image.resize(next_w, next_h);
        data = image.to_png();
        size = image.get_size();
    }
    Ok(EncodedBrowserImage { data, width: size.width, height: size.height })
}

#[cfg(test)]
mod tests {
    use super::{encode_browser_image, ImageSize, NativeImage};

    struct Fake {
        empty: bool,
        size: ImageSize,
        png: Vec<u8>,
    }
    impl NativeImage for Fake {
        fn is_empty(&self) -> bool { self.empty }
        fn to_png(&self) -> Vec<u8> { self.png.clone() }
        fn get_size(&self) -> ImageSize { self.size }
        fn resize(&self, width: u32, height: u32) -> Box<dyn NativeImage> {
            Box::new(Fake { empty: false, size: ImageSize { width, height }, png: vec![0; self.png.len()] })
        }
    }

    #[test]
    fn rejects_empty_and_scales_oversized() {
        let empty = Box::new(Fake { empty: true, size: ImageSize::default(), png: vec![] });
        assert_eq!(encode_browser_image(empty, 100.0, 10).unwrap_err().code, "PAGE_NOT_READY");
        let big = Box::new(Fake { empty: false, size: ImageSize { width: 400, height: 200 }, png: vec![0; 4] });
        let out = encode_browser_image(big, 100.0, 1024).unwrap();
        assert_eq!((out.width, out.height), (100, 50));
        assert_eq!(out.data.len(), 4);
    }
}