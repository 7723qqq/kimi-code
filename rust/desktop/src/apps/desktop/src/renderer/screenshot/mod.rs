//! Screenshot overlay, editor, geometry/PNG model and pin window
//! (apps/desktop/src/renderer/screenshot/*).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

#[path = "ScreenshotOverlay.rs"]
pub mod screenshot_overlay;
#[path = "editor.rs"]
pub mod editor;
#[path = "model.rs"]
pub mod model;

pub use model::*;
pub mod export;
pub mod geometry;
#[path = "latest-frame.rs"]
pub mod latest_frame;
pub mod loupe;
#[path = "loupe-pixels.rs"]
pub mod loupe_pixels;
pub mod main;
pub mod ScreenshotLoupe;
pub mod types;
