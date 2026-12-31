//! Browser responsive viewport resize handles.
//! Port of `apps/desktop/src/renderer/components/browser/BrowserViewportResize.vue`.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::apps::desktop::src::renderer::lib::browserViewportResize::{
    browser_viewport_resize_request, resized_browser_viewport, BrowserViewportDelta,
    BrowserViewportSize, BrowserViewportStart,
};
use crate::apps::desktop::src::shared::browser_device::BrowserDeviceState;
use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/browser/BrowserViewportResize.vue";
pub const TS_LINES: usize = 91;

pub const TS_FUNCTIONS: &[&str] = &["resizedBrowserViewport", "browserViewportResizeRequest"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub device: Value,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrowserViewportFrame {
    pub left: f64,
    pub top: f64,
    pub width: f64,
    pub height: f64,
}

pub fn browser_viewport_frame(
    available_width: f64,
    available_height: f64,
    device: &BrowserDeviceState,
) -> BrowserViewportFrame {
    let width = available_width.min((device.width as f64 * device.display_scale).round());
    let height = available_height.min((device.height as f64 * device.display_scale).round());
    BrowserViewportFrame {
        left: ((available_width - width) / 2.0).floor().max(0.0),
        top: ((available_height - height) / 2.0).floor().max(0.0),
        width,
        height,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserViewportGesture {
    pub start_x: f64,
    pub start_y: f64,
    pub width: f64,
    pub height: f64,
    pub scale: f64,
    pub axis: String,
    pub available: BrowserViewportSize,
}

impl BrowserViewportGesture {
    pub fn size_for(&self, x: f64, y: f64) -> BrowserViewportSize {
        resized_browser_viewport(
            BrowserViewportStart {
                width: self.width,
                height: self.height,
                scale: self.scale,
            },
            BrowserViewportDelta {
                x: x - self.start_x,
                y: y - self.start_y,
            },
            &self.axis,
            self.available,
        )
    }
}

pub fn browser_viewport_keyboard_resize(
    device: &BrowserDeviceState,
    key: &str,
    shift: bool,
    axis: &str,
) -> Option<(i64, i64)> {
    let step = if shift { 10 } else { 1 };
    let (dx, dy) = match key.to_ascii_lowercase().as_str() {
        "arrowleft" => (-step, 0),
        "arrowright" => (step, 0),
        "arrowup" => (0, -step),
        "arrowdown" => (0, step),
        _ => return None,
    };
    let dx = if axis == "height" { 0 } else { dx };
    let dy = if axis == "width" { 0 } else { dy };
    Some((device.width + dx, device.height + dy))
}

fn viewport_resize_request_value(device: &BrowserDeviceState, width: i64, height: i64) -> Value {
    let request = browser_viewport_resize_request(
        &device.scale_mode,
        device.requested_scale,
        width as f64,
        height as f64,
    );
    let mut map = serde_json::Map::new();
    map.insert("enabled".to_string(), json!(request.enabled));
    map.insert("profileId".to_string(), json!(request.profile_id));
    map.insert("orientation".to_string(), json!(request.orientation));
    map.insert("scaleMode".to_string(), json!(request.scale_mode));
    map.insert("width".to_string(), json!(request.width as i64));
    map.insert("height".to_string(), json!(request.height as i64));
    if let Some(scale) = request.scale {
        map.insert("scale".to_string(), json!(scale));
    }
    Value::Object(map)
}

thread_local! {
    static VIEWPORT_GESTURE: std::cell::RefCell<Option<BrowserViewportGesture>> =
        std::cell::RefCell::new(None);
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ViewportResizeController {
    pub pending: Option<Value>,
    pub running: bool,
    pub disposed: bool,
    pub dragging: bool,
    pub gesture: Option<BrowserViewportGesture>,
    pub available: BrowserViewportSize,
}

impl ViewportResizeController {
    pub fn drain(&mut self) -> Vec<Value> {
        if self.running {
            return Vec::new();
        }
        self.running = true;
        let mut out = Vec::new();
        while !self.disposed {
            let Some(request) = self.pending.take() else {
                break;
            };
            out.push(request);
        }
        self.running = false;
        out
    }

    pub fn update(&mut self, device: &BrowserDeviceState, width: i64, height: i64) -> Value {
        let request = viewport_resize_request_value(device, width, height);
        self.pending = Some(request.clone());
        request
    }

    pub fn start(
        &mut self,
        x: f64,
        y: f64,
        device: &BrowserDeviceState,
        axis: &str,
    ) {
        self.gesture = Some(BrowserViewportGesture {
            start_x: x,
            start_y: y,
            width: device.width as f64,
            height: device.height as f64,
            scale: device.display_scale.max(0.01),
            axis: axis.to_string(),
            available: self.available,
        });
        self.dragging = true;
    }

    pub fn r#move(&mut self, device: &BrowserDeviceState, x: f64, y: f64) -> Option<Value> {
        let size = self.gesture.as_ref()?.size_for(x, y);
        Some(self.update(device, size.width as i64, size.height as i64))
    }

    pub fn stop(&mut self) {
        self.gesture = None;
        self.dragging = false;
    }

    pub fn keydown(
        &mut self,
        device: &BrowserDeviceState,
        key: &str,
        shift: bool,
        axis: &str,
    ) -> Option<Value> {
        let (width, height) = browser_viewport_keyboard_resize(device, key, shift, axis)?;
        Some(self.update(device, width, height))
    }
}

impl Desktop {
    pub fn browser_viewport_resize_request(&mut self, width: i64, height: i64, cx: &mut Context<Self>) {
        let Some(device) = self
            .browser_tabs
            .get(self.browser_active_tab)
            .and_then(|tab| tab.device.clone())
        else {
            return;
        };
        let request = viewport_resize_request_value(&device, width, height);
        self.browser_device_apply_request(request, cx);
    }

    pub fn browser_viewport_resize_key(&mut self, axis: &str, key: &str, shift: bool, cx: &mut Context<Self>) -> bool {
        let Some(device) = self
            .browser_tabs
            .get(self.browser_active_tab)
            .and_then(|tab| tab.device.clone())
        else {
            return false;
        };
        if device.profile_id != "responsive" {
            return false;
        }
        let Some((w, h)) = browser_viewport_keyboard_resize(&device, key, shift, axis) else {
            return false;
        };
        self.browser_viewport_resize_request(w, h, cx);
        true
    }
}

pub fn browser_viewport_resize_el(
    host: &mut Desktop,
    th: Theme,
    device: &BrowserDeviceState,
    cx: &mut Context<Desktop>,
) -> AnyElement {
    if device.profile_id != "responsive" {
        return div().into_any_element();
    }
    let available = BrowserViewportSize {
        width: host.browser_host_bounds.0.max(1.0),
        height: host.browser_host_bounds.1.max(1.0),
    };
    let frame = browser_viewport_frame(available.width, available.height, device);
    let handle = |id: &'static str,
                  left: f32,
                  top: f32,
                  width: f32,
                  height: f32,
                  axis: &'static str,
                  cursor: gpui_kit::CursorStyle,
                  cx: &mut Context<Desktop>| {
        let mut el = div()
            .id(id)
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(width))
            .h(px(height))
            .cursor(cursor)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &MouseDownEvent, _window, cx| {
                    cx.stop_propagation();
                    let Some(device) = this
                        .browser_tabs
                        .get(this.browser_active_tab)
                        .and_then(|tab| tab.device.clone())
                    else {
                        return;
                    };
                    VIEWPORT_GESTURE.with(|slot| {
                        *slot.borrow_mut() = Some(BrowserViewportGesture {
                            start_x: f32::from(ev.position.x) as f64,
                            start_y: f32::from(ev.position.y) as f64,
                            width: device.width as f64,
                            height: device.height as f64,
                            scale: device.display_scale.max(0.01),
                            axis: axis.to_string(),
                            available,
                        });
                    });
                }),
            )
            .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _window, cx| {
                let size = VIEWPORT_GESTURE.with(|slot| {
                    slot.borrow().as_ref().map(|gesture| {
                        gesture.size_for(
                            f32::from(ev.position.x) as f64,
                            f32::from(ev.position.y) as f64,
                        )
                    })
                });
                if let Some(size) = size {
                    this.browser_viewport_resize_request(size.width as i64, size.height as i64, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|_this, _ev, _window, _cx| {
                    VIEWPORT_GESTURE.with(|slot| {
                        *slot.borrow_mut() = None;
                    });
                }),
            )
            .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, _window, cx| {
                if this.browser_viewport_resize_key(
                    axis,
                    &ev.keystroke.key,
                    ev.keystroke.modifiers.shift,
                    cx,
                ) {
                    cx.stop_propagation();
                }
            }));
        if width <= 8.0 && height > 24.0 {
            el = el.child(
                div()
                    .absolute()
                    .left(px(2.))
                    .top(px(height / 2.0 - 12.0))
                    .w(px(4.))
                    .h(px(24.))
                    .rounded(px(2.))
                    .bg(th.line_strong),
            );
        } else if height <= 8.0 && width > 24.0 {
            el = el.child(
                div()
                    .absolute()
                    .left(px(width / 2.0 - 12.0))
                    .top(px(2.))
                    .w(px(24.))
                    .h(px(4.))
                    .rounded(px(2.))
                    .bg(th.line_strong),
            );
        } else if width <= 20.0 && height <= 20.0 {
            el = el.child(
                div()
                    .w(px(8.))
                    .h(px(8.))
                    .rounded(px(2.))
                    .border(px(1.))
                    .border_color(th.line_strong)
                    .bg(th.bg),
            );
        }
        el.into_any_element()
    };
    let overlay = div()
        .id("browser-viewport-resize")
        .absolute()
        .left(px(frame.left as f32))
        .top(px(frame.top as f32))
        .w(px(frame.width as f32))
        .h(px(frame.height as f32))
        .child(handle(
            "browser-resize-width",
            frame.width as f32 - 8.0,
            0.0,
            8.0,
            frame.height as f32,
            "width",
            gpui_kit::CursorStyle::ResizeLeftRight,
            cx,
        ))
        .child(handle(
            "browser-resize-height",
            0.0,
            frame.height as f32 - 8.0,
            frame.width as f32,
            8.0,
            "height",
            gpui_kit::CursorStyle::ResizeUpDown,
            cx,
        ))
        .child(handle(
            "browser-resize-both",
            frame.width as f32 - 12.0,
            frame.height as f32 - 12.0,
            12.0,
            12.0,
            "both",
            gpui_kit::CursorStyle::ResizeUpLeftDownRight,
            cx,
        ));
    overlay.into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(width: i64, height: i64) -> BrowserDeviceState {
        BrowserDeviceState {
            profile_id: "responsive".to_string(),
            orientation: "portrait".to_string(),
            width,
            height,
            device_scale_factor: 2.0,
            mobile: true,
            touch: true,
            scale_mode: "fit".to_string(),
            requested_scale: 1.0,
            display_scale: 0.5,
            max_display_scale: 0.5,
        }
    }

    #[core::prelude::v1::test]
    fn centers_frame_and_clamps_to_available_space() {
        let frame = browser_viewport_frame(500.0, 400.0, &device(393, 852));
        assert_eq!(frame.width, 197.0);
        assert_eq!(frame.height, 400.0);
        assert_eq!(frame.left, 151.0);
        assert_eq!(frame.top, 0.0);
        let frame = browser_viewport_frame(100.0, 100.0, &device(393, 852));
        assert_eq!((frame.width, frame.height), (100.0, 100.0));
    }

    #[core::prelude::v1::test]
    fn gesture_locks_axis_and_respects_scale() {
        let gesture = BrowserViewportGesture {
            start_x: 100.0,
            start_y: 100.0,
            width: 400.0,
            height: 800.0,
            scale: 0.5,
            axis: "width".to_string(),
            available: BrowserViewportSize { width: 1000.0, height: 1000.0 },
        };
        let size = gesture.size_for(110.0, 120.0);
        assert_eq!(size.width, 440.0);
        assert_eq!(size.height, 800.0);
    }

    #[core::prelude::v1::test]
    fn keyboard_resize_steps_by_one_or_ten() {
        let d = device(400, 800);
        assert_eq!(browser_viewport_keyboard_resize(&d, "ArrowRight", false, "both"), Some((401, 800)));
        assert_eq!(browser_viewport_keyboard_resize(&d, "ArrowDown", true, "width"), Some((400, 800)));
        assert_eq!(browser_viewport_keyboard_resize(&d, "ArrowUp", true, "height"), Some((400, 790)));
        assert_eq!(browser_viewport_keyboard_resize(&d, "Escape", false, "both"), None);
    }

    #[core::prelude::v1::test]
    fn resize_request_uses_scale_mode_and_orientation() {
        let d = device(400, 800);
        let request = viewport_resize_request_value(&d, 900, 400);
        assert_eq!(request["profileId"], json!("responsive"));
        assert_eq!(request["scaleMode"], json!("fit"));
        assert_eq!(request["orientation"], json!("landscape"));
        assert_eq!(request["width"], json!(900));
        assert_eq!(request["height"], json!(400));
    }
}
