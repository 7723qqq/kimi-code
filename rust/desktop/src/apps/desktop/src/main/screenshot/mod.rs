//! Screenshot main-process modules
//! (apps/desktop/src/main/screenshot/*.ts).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]



#[path = "screenshot-source.rs"]
pub mod screenshot_source;
#[path = "screenshot-windows.rs"]
pub mod screenshot_windows;

pub use screenshot_source::*;
pub use screenshot_windows::*;

use crate::prelude::*;

#[path = "screenshot-frame.rs"]
pub mod screenshot_frame;
pub use screenshot_frame::*;

#[path = "screenshot-output.rs"]
pub mod screenshot_output;
pub use screenshot_output::*;
pub mod controller;
#[path = "native-inspect.rs"]
pub mod native_inspect;
#[path = "screenshot-capture-stream.rs"]
pub mod screenshot_capture_stream;
#[path = "screenshot-diagnostics.rs"]
pub mod screenshot_diagnostics;
#[path = "screenshot-fake-frame.rs"]
pub mod screenshot_fake_frame;
#[path = "screenshot-native.rs"]
pub mod screenshot_native;
#[path = "screenshot-overlay-preload.rs"]
pub mod screenshot_overlay_preload;
#[path = "screenshot-pin-preload.rs"]
pub mod screenshot_pin_preload;
