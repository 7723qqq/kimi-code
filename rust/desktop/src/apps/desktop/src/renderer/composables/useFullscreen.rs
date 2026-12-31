//! Port of `apps/desktop/src/renderer/composables/useFullscreen.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::sync::Mutex;
use std::sync::OnceLock;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/composables/useFullscreen.ts";
pub const TS_LINES: usize = 34;

pub trait FullscreenBridge {
    fn is_fullscreen(&self) -> bool;
    fn on_fullscreen_changed(&mut self, callback: Box<dyn Fn(bool) + Send>);
}

pub struct FullscreenTracker {
    pub is_fullscreen: bool,
}

pub fn create_fullscreen_tracker(bridge: Option<&mut impl FullscreenBridge>) -> FullscreenTracker {
    let mut is_fullscreen = false;
    if let Some(bridge) = bridge {
        is_fullscreen = bridge.is_fullscreen();
        global_tracker().lock().unwrap().is_fullscreen = is_fullscreen;
        bridge.on_fullscreen_changed(Box::new(|flag| {
            if let Ok(mut tracker) = global_tracker().lock() {
                apply_fullscreen_changed(&mut tracker, flag);
            }
        }));
    }
    FullscreenTracker { is_fullscreen }
}

pub struct DesktopFullscreenBridge {
    fullscreen: std::sync::Arc<Mutex<bool>>,
    listeners: Vec<Box<dyn Fn(bool) + Send>>,
}

impl Default for DesktopFullscreenBridge {
    fn default() -> Self {
        Self { fullscreen: std::sync::Arc::new(Mutex::new(false)), listeners: Vec::new() }
    }
}

impl DesktopFullscreenBridge {
    pub fn set_fullscreen(&self, fullscreen: bool) {
        if let Ok(mut flag) = self.fullscreen.lock() {
            *flag = fullscreen;
        }
        for listener in &self.listeners {
            listener(fullscreen);
        }
    }
}

impl FullscreenBridge for DesktopFullscreenBridge {
    fn is_fullscreen(&self) -> bool {
        self.fullscreen.lock().map(|g| *g).unwrap_or(false)
    }

    fn on_fullscreen_changed(&mut self, callback: Box<dyn Fn(bool) + Send>) {
        self.listeners.push(callback);
    }
}

pub fn apply_fullscreen_changed(tracker: &mut FullscreenTracker, flag: bool) {
    tracker.is_fullscreen = flag;
}

fn global_tracker() -> &'static Mutex<FullscreenTracker> {
    static TRACKER: OnceLock<Mutex<FullscreenTracker>> = OnceLock::new();
    TRACKER.get_or_init(|| Mutex::new(FullscreenTracker { is_fullscreen: false }))
}

pub fn use_fullscreen() -> bool {
    global_tracker().lock().unwrap().is_fullscreen
}

pub fn set_global_fullscreen(flag: bool) {
    global_tracker().lock().unwrap().is_fullscreen = flag;
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Bridge {
        initial: bool,
        subscribed: bool,
    }
    impl FullscreenBridge for Bridge {
        fn is_fullscreen(&self) -> bool { self.initial }
        fn on_fullscreen_changed(&mut self, _: Box<dyn Fn(bool) + Send>) { self.subscribed = true; }
    }

    #[core::prelude::v1::test]
    fn tracks_initial_and_changes() {
        let mut bridge = Bridge { initial: true, subscribed: false };
        let tracker = create_fullscreen_tracker(Some(&mut bridge));
        assert!(bridge.subscribed);
        assert!(tracker.is_fullscreen);
        let mut tracker = tracker;
        apply_fullscreen_changed(&mut tracker, false);
        assert!(!tracker.is_fullscreen);
        let no_bridge: Option<&mut Bridge> = None;
        assert!(!create_fullscreen_tracker(no_bridge).is_fullscreen);
        set_global_fullscreen(true);
        assert!(use_fullscreen());
        set_global_fullscreen(false);
    }
}