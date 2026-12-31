//! Window bounds persistence, deep links and shortcut bindings
//! (main/window/window-lifecycle.ts, shared/deep-link.ts, renderer/lib/keymap.ts).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]



#[path = "window-corners.rs"]
pub mod window_corners;
#[path = "window-lifecycle.rs"]
pub mod window_lifecycle;
#[path = "white-screen-watchdog.rs"]
pub mod white_screen_watchdog;

pub use window_corners::*;
pub use window_lifecycle::*;
pub use white_screen_watchdog::*;

use crate::prelude::*;
use crate::pathEncoding::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;
use crate::prelude::*;







pub fn window_state_path() -> PathBuf {
    kimi_home().join("window-state.json")
}


pub fn load_saved_window_bounds() -> Option<(f32, f32, Option<f32>, Option<f32>)> {
    let text = std::fs::read_to_string(window_state_path()).ok()?;
    let parsed: Value = serde_json::from_str(&text).ok()?;
    let width = parsed.get("width")?.as_f64()? as f32;
    let height = parsed.get("height")?.as_f64()? as f32;
    if !(width > 0.0 && height > 0.0 && width.is_finite() && height.is_finite()) {
        return None;
    }
    let x = parsed.get("x").and_then(Value::as_f64).map(|v| v as f32).filter(|value| value.is_finite());
    let y = parsed.get("y").and_then(Value::as_f64).map(|v| v as f32).filter(|value| value.is_finite());
    Some((width, height, x, y))
}

pub fn save_window_bounds(bounds: Bounds<Pixels>) {
    let path = window_state_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let value = json!({
        "width": f32::from(bounds.size.width),
        "height": f32::from(bounds.size.height),
        "x": f32::from(bounds.origin.x),
        "y": f32::from(bounds.origin.y),
    });
    if let Err(error) = crate::app::atomic_json::write_atomic_json_sync(&path, &value) { crate::diagnostics::log::warn(&format!("Could not persist native window bounds: {error}")); }
}

pub fn initial_window_bounds(displays: &[Bounds<Pixels>]) -> WindowBounds {
    pub fn clamp_visible(v: f32, lo: f32, hi: f32) -> f32 {
        if lo > hi {
            lo
        } else {
            v.clamp(lo, hi)
        }
    }
    let centered = |w: f32, h: f32| -> Bounds<Pixels> {
        if let Some(d) = displays.first() {
            let dw = f32::from(d.size.width);
            let dh = f32::from(d.size.height);
            let cw = w.min(dw);
            let ch = h.min(dh);
            Bounds {
                origin: point(
                    px(f32::from(d.origin.x) + ((dw - cw) / 2.0).max(0.0)),
                    px(f32::from(d.origin.y) + ((dh - ch) / 2.0).max(0.0)),
                ),
                size: size(px(cw), px(ch)),
            }
        } else {
            Bounds {
                origin: Point::default(),
                size: size(px(w), px(h)),
            }
        }
    };
    let Some((w, h, saved_x, saved_y)) = load_saved_window_bounds() else {
        return WindowBounds::Windowed(centered(1440.0, 900.0));
    };
    let display = displays
        .iter()
        .find(|d| {
            let (Some(x), Some(y)) = (saved_x, saved_y) else {
                return false;
            };
            x >= f32::from(d.origin.x)
                && x < f32::from(d.origin.x) + f32::from(d.size.width)
                && y >= f32::from(d.origin.y)
                && y < f32::from(d.origin.y) + f32::from(d.size.height)
        })
        .or_else(|| displays.first());
    let Some(d) = display else {
        return WindowBounds::Windowed(centered(w, h));
    };
    let (dw, dh) = (f32::from(d.size.width), f32::from(d.size.height));
    if w >= dw * 0.95 && h >= dh * 0.95 {
        return WindowBounds::Windowed(centered(1440.0, 900.0));
    }
    let x = clamp_visible(
        saved_x.unwrap_or(0.0),
        f32::from(d.origin.x) - w + 100.0,
        f32::from(d.origin.x) + dw - 100.0,
    );
    let y = clamp_visible(
        saved_y.unwrap_or(0.0),
        f32::from(d.origin.y),
        f32::from(d.origin.y) + dh - 100.0,
    );
    WindowBounds::Windowed(Bounds {
        origin: point(px(x), px(y)),
        size: size(px(w), px(h)),
    })
}
#[path = "main-window.rs"]
pub mod main_window;
#[path = "window-diagnostics.rs"]
pub mod window_diagnostics;
#[path = "window-registry.rs"]
pub mod window_registry;
#[path = "native-quit-window.rs"]
pub mod native_quit_window;
