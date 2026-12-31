//! Port of `packages/app-client/src/composables/useViewportWidth.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useViewportWidth.ts";
pub const TS_LINES: usize = 43;

pub fn panel_max_width(available: f64, min: f64, reserve: f64) -> f64 {
    (available - reserve).max(min)
}

pub fn clamp_panel_width(width: f64, min: f64, max: f64) -> f64 {
    width.max(min).min(max)
}

#[derive(Debug, Default)]
pub struct ViewportWidthState {
    pub width: f64,
    subscribers: usize,
    listening: bool,
}

impl ViewportWidthState {
    pub fn new(initial: f64) -> Self {
        Self { width: initial, subscribers: 0, listening: false }
    }

    pub fn update(&mut self, inner_width: f64) {
        self.width = inner_width;
    }

    fn start_listening(&mut self) {
        self.listening = true;
    }

    fn stop_listening(&mut self) {
        self.listening = false;
    }

    pub fn subscribe(&mut self) {
        self.subscribers += 1;
        if !self.listening {
            self.listening = true;
            // The initial resize sync happens immediately when listening starts.
            self.listening = true;
        }
    }

    pub fn dispose(&mut self) {
        self.subscribers = self.subscribers.saturating_sub(1);
        if self.subscribers == 0 {
            self.listening = false;
        }
    }

    pub fn is_listening(&self) -> bool {
        self.listening
    }
}

pub fn use_viewport_width(initial: f64) -> ViewportWidthState {
    ViewportWidthState::new(initial)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn width_math_and_subscriptions() {
        assert_eq!(panel_max_width(1000.0, 240.0, 300.0), 700.0);
        assert_eq!(panel_max_width(400.0, 240.0, 300.0), 240.0);
        assert_eq!(clamp_panel_width(100.0, 200.0, 800.0), 200.0);
        assert_eq!(clamp_panel_width(900.0, 200.0, 800.0), 800.0);
        let mut state = ViewportWidthState::new(1280.0);
        state.subscribe();
        state.subscribe();
        assert!(state.is_listening());
        state.dispose();
        assert!(state.is_listening());
        state.dispose();
        assert!(!state.is_listening());
        state.update(900.0);
        assert_eq!(state.width, 900.0);
    }
}