//! Port of `apps/desktop/src/renderer/composables/useWindowMode.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/composables/useWindowMode.ts";
pub const TS_LINES: usize = 52;
pub const STORAGE_KEY: &str = "kimi-window-mode";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowMode {
    Windowed,
    Fullscreen,
}

impl WindowMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Windowed => "windowed",
            Self::Fullscreen => "fullscreen",
        }
    }
}

pub fn read_stored_window_mode(value: Option<&str>) -> WindowMode {
    if value == Some("fullscreen") { WindowMode::Fullscreen } else { WindowMode::Windowed }
}

pub fn bridge<T>(candidate: Option<T>) -> Option<T> {
    candidate
}

pub fn read_stored(value: Option<&str>) -> WindowMode {
    read_stored_window_mode(value)
}

pub fn write_stored(mode: WindowMode, storage_set: &impl Fn(&str, &str) -> bool) -> bool {
    storage_set(STORAGE_KEY, mode.as_str())
}

pub fn use_window_mode(stored: Option<&str>) -> WindowModeController {
    WindowModeController::new(stored)
}

pub trait WindowModeBridge {
    fn is_fullscreen(&self) -> Result<bool, ()>;
    fn set_fullscreen(&mut self, fullscreen: bool);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopWindowModeBridge {
    pub fullscreen: bool,
}

impl WindowModeBridge for DesktopWindowModeBridge {
    fn is_fullscreen(&self) -> Result<bool, ()> { Ok(self.fullscreen) }
    fn set_fullscreen(&mut self, fullscreen: bool) { self.fullscreen = fullscreen; }
}

pub struct WindowModeController {
    pub mode: WindowMode,
}

impl WindowModeController {
    pub fn new(stored: Option<&str>) -> Self {
        Self { mode: read_stored_window_mode(stored) }
    }

    pub fn set_mode(&mut self, next: WindowMode, storage_set: &impl Fn(&str, &str) -> bool, bridge: Option<&mut impl WindowModeBridge>) {
        self.mode = next;
        let _ = storage_set(STORAGE_KEY, next.as_str());
        if let Some(bridge) = bridge {
            bridge.set_fullscreen(next == WindowMode::Fullscreen);
        }
    }

    pub fn on_mounted(&mut self, bridge: Option<&impl WindowModeBridge>) {
        if let Some(bridge) = bridge {
            if let Ok(fullscreen) = bridge.is_fullscreen() {
                self.mode = if fullscreen { WindowMode::Fullscreen } else { WindowMode::Windowed };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Bridge { fullscreen: bool, set_calls: Vec<bool> }
    impl WindowModeBridge for Bridge {
        fn is_fullscreen(&self) -> Result<bool, ()> { Ok(self.fullscreen) }
        fn set_fullscreen(&mut self, fullscreen: bool) { self.set_calls.push(fullscreen); }
    }

    #[core::prelude::v1::test]
    fn stores_and_syncs_window_mode() {
        assert_eq!(read_stored_window_mode(None), WindowMode::Windowed);
        assert_eq!(read_stored_window_mode(Some("fullscreen")), WindowMode::Fullscreen);
        let mut controller = WindowModeController::new(None);
        let stored = std::cell::RefCell::new(Vec::<(String, String)>::new());
        let mut bridge = Bridge { fullscreen: false, set_calls: vec![] };
        controller.set_mode(WindowMode::Fullscreen, &|k, v| { stored.borrow_mut().push((k.into(), v.into())); true }, Some(&mut bridge));
        assert_eq!(controller.mode, WindowMode::Fullscreen);
        assert_eq!(stored.borrow()[0], ("kimi-window-mode".to_string(), "fullscreen".to_string()));
        assert_eq!(bridge.set_calls, vec![true]);
        let mut controller2 = WindowModeController::new(Some("windowed"));
        controller2.on_mounted(Some(&Bridge { fullscreen: true, set_calls: vec![] }));
        assert_eq!(controller2.mode, WindowMode::Fullscreen);
    }
}