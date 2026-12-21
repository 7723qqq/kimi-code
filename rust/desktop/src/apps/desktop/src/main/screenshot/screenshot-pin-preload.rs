//! Port of `apps/desktop/src/main/screenshot/screenshot-pin-preload.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::Value;

pub const TS_SOURCE: &str = "apps/desktop/src/main/screenshot/screenshot-pin-preload.ts";
pub const TS_LINES: usize = 29;
pub const PIN_BRIDGE_KEY: &str = "pinBridge";
pub const CHANNEL_CLOSE: &str = "kimi:shot-pin-close";
pub const CHANNEL_READY: &str = "kimi:shot-pin-ready";
pub const CHANNEL_RESIZE_EDGE: &str = "kimi:shot-pin-resize-edge";
pub const CHANNEL_RESIZE: &str = "kimi:shot-pin-resize";
pub const CHANNEL_MOVE: &str = "kimi:shot-pin-move";

pub trait PinIpc {
    fn send(&mut self, channel: &str, args: Vec<Value>);
}

pub trait PinBridgeApi {
    fn resize_from_edge(&mut self, edge: &str, delta_x: f64, delta_y: f64);
    fn ready(&mut self);
    fn failed(&mut self);
    fn close(&mut self);
    fn resize(&mut self, scale_delta: f64);
    fn r#move(&mut self, delta_x: f64, delta_y: f64);
}

pub struct ScreenshotPinBridge<'a, I: PinIpc> {
    pub platform: &'a str,
    ipc: &'a mut I,
}

impl<'a, I: PinIpc> ScreenshotPinBridge<'a, I> {
    pub fn new(platform: &'a str, ipc: &'a mut I) -> Self { Self { platform, ipc } }
}

impl<'a, I: PinIpc> PinBridgeApi for ScreenshotPinBridge<'a, I> {
    fn resize_from_edge(&mut self, edge: &str, delta_x: f64, delta_y: f64) {
        let _ = edge;
        if delta_x.is_finite() && delta_y.is_finite() {
            self.ipc.send(CHANNEL_RESIZE_EDGE, vec![Value::String(edge.to_string()), Value::from(delta_x), Value::from(delta_y)]);
        }
    }
    fn ready(&mut self) { self.ipc.send(CHANNEL_READY, vec![Value::Bool(true)]); }
    fn failed(&mut self) { self.ipc.send(CHANNEL_READY, vec![Value::Bool(false)]); }
    fn close(&mut self) { self.ipc.send(CHANNEL_CLOSE, vec![]); }
    fn resize(&mut self, scale_delta: f64) {
        if scale_delta.is_finite() { self.ipc.send(CHANNEL_RESIZE, vec![Value::from(scale_delta)]); }
    }
    fn r#move(&mut self, delta_x: f64, delta_y: f64) {
        if delta_x.is_finite() && delta_y.is_finite() {
            self.ipc.send(CHANNEL_MOVE, vec![Value::from(delta_x), Value::from(delta_y)]);
        }
    }
}

pub fn expose_pin_bridge<I: PinIpc>(
    platform: &str,
    ipc: &mut I,
    expose: impl FnOnce(&str, &dyn Fn(&str) -> Option<Value>, &mut dyn PinBridgeApi),
) {
    let platform_owned = platform.to_string();
    let get = move |prop: &str| -> Option<Value> {
        match prop {
            "platform" => Some(Value::String(platform_owned.clone())),
            _ => None,
        }
    };
    let mut bridge = ScreenshotPinBridge::new(platform, ipc);
    expose(PIN_BRIDGE_KEY, &get, &mut bridge);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn validates_numbers_and_sends_channels() {
        #[derive(Default)]
        struct Ipc(Vec<(String, Vec<Value>)>);
        impl PinIpc for Ipc {
            fn send(&mut self, channel: &str, args: Vec<Value>) { self.0.push((channel.to_string(), args)); }
        }
        let mut ipc = Ipc::default();
        let mut bridge = ScreenshotPinBridge::new("linux", &mut ipc);
        bridge.resize_from_edge("right", 1.0, f64::NAN);
        bridge.resize_from_edge("left", 2.0, 3.0);
        bridge.ready();
        bridge.failed();
        bridge.close();
        bridge.resize(f64::INFINITY);
        bridge.resize(1.5);
        bridge.r#move(4.0, 5.0);
        drop(bridge);
        assert_eq!(ipc.0.len(), 6);
        assert_eq!(ipc.0[0].0, CHANNEL_RESIZE_EDGE);
        assert_eq!(ipc.0[0].1[0], Value::from("left"));
        assert_eq!(ipc.0[1], (CHANNEL_READY.to_string(), vec![Value::Bool(true)]));
        assert_eq!(ipc.0[2], (CHANNEL_READY.to_string(), vec![Value::Bool(false)]));
        assert_eq!(ipc.0[3], (CHANNEL_CLOSE.to_string(), vec![]));
        assert_eq!(ipc.0[4].0, CHANNEL_RESIZE);
        assert_eq!(ipc.0[5].0, CHANNEL_MOVE);
    }
}