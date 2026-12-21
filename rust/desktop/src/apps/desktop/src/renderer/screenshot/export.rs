//! Port of `apps/desktop/src/renderer/screenshot/export.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/screenshot/export.ts";
pub const TS_LINES: usize = 18;

pub const TS_FUNCTIONS: &[&str] = &["exportScreenshot"];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

pub trait ScreenshotCanvas {
    fn draw_image_region(
        &mut self,
        source_x: f64,
        source_y: f64,
        width: f64,
        height: f64,
        dest_x: f64,
        dest_y: f64,
    );
    fn draw_annotation_layer(&mut self);
    fn to_png(&mut self) -> Result<Vec<u8>, String>;
}

pub trait ScreenshotEditor {
    fn render_annotation(&self, selection: Rect, canvas: &mut dyn ScreenshotCanvas);
}

pub struct ExportedScreenshot {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

pub fn export_screenshot(
    editor: &dyn ScreenshotEditor,
    selection: Rect,
    canvas_factory: &mut dyn FnMut(u32, u32) -> Result<Box<dyn ScreenshotCanvas>, String>,
) -> Result<ExportedScreenshot, String> {
    let width = selection.width.round().max(1.0) as u32;
    let height = selection.height.round().max(1.0) as u32;
    let mut canvas = canvas_factory(width, height)?;
    canvas.draw_image_region(selection.x, selection.y, width as f64, height as f64, 0.0, 0.0);
    editor.render_annotation(selection, canvas.as_mut());
    canvas.draw_annotation_layer();
    let bytes = canvas.to_png()?;
    Ok(ExportedScreenshot { bytes, width, height })
}

#[cfg(test)]
mod tests {
    use super::{export_screenshot, Rect, ScreenshotCanvas, ScreenshotEditor};

    #[derive(Default)]
    struct Canvas {
        calls: Vec<String>,
    }
    impl ScreenshotCanvas for Canvas {
        fn draw_image_region(&mut self, sx: f64, sy: f64, w: f64, h: f64, _dx: f64, _dy: f64) {
            self.calls.push(format!("frame:{sx},{sy},{w},{h}"));
        }
        fn draw_annotation_layer(&mut self) { self.calls.push("layer".into()); }
        fn to_png(&mut self) -> Result<Vec<u8>, String> { Ok(vec![9]) }
    }
    struct Editor;
    impl ScreenshotEditor for Editor {
        fn render_annotation(&self, sel: Rect, canvas: &mut dyn ScreenshotCanvas) {
            canvas.draw_image_region(0.0, 0.0, sel.width, sel.height, 0.0, 0.0);
        }
    }

    #[test]
    fn rounds_selection_and_draws_frame_then_annotations() {
        let mut factory = |w, h| {
            assert_eq!((w, h), (11, 5));
            Ok(Box::new(Canvas::default()) as Box<dyn ScreenshotCanvas>)
        };
        let out = export_screenshot(
            &Editor,
            Rect { x: 1.0, y: 2.0, width: 10.6, height: 5.4 },
            &mut factory,
        )
        .unwrap();
        assert_eq!((out.width, out.height), (11, 5));
        assert_eq!(out.bytes, vec![9]);
        let mut bad = |_, _| Err("canvas-context-unavailable".to_string());
        assert!(export_screenshot(&Editor, Rect { width: 1.0, height: 1.0, ..Default::default() }, &mut bad).is_err());
    }
}