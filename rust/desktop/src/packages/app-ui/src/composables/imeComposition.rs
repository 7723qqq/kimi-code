pub const COMPOSITION_END_GUARD_MS: f64 = 100.0;

#[derive(Debug, Clone, PartialEq)]
pub struct ImeCompositionState {
    composing: bool,
    composition_ended_at: Option<f64>,
}

impl Default for ImeCompositionState {
    fn default() -> Self {
        Self::new()
    }
}

impl ImeCompositionState {
    pub fn new() -> Self {
        Self { composing: false, composition_ended_at: None }
    }

    pub fn on_composition_start(&mut self) {
        self.composing = true;
        self.composition_ended_at = None;
    }

    pub fn on_composition_end(&mut self, now_ms: f64) {
        self.composing = false;
        self.composition_ended_at = Some(now_ms);
    }

    pub fn reset_ime_composition(&mut self) {
        self.composing = false;
        self.composition_ended_at = None;
    }

    pub fn is_composing(&self) -> bool {
        self.composing
    }

    pub fn is_ime_key_event(
        &self,
        event_is_composing: bool,
        event_key_code: i32,
        now_ms: f64,
    ) -> bool {
        if self.composing || event_is_composing || event_key_code == 229 {
            return true;
        }
        match self.composition_ended_at {
            Some(ended_at) => now_ms - ended_at < COMPOSITION_END_GUARD_MS,
            None => false,
        }
    }
}

fn install(installed: &mut bool) -> bool {
    if *installed {
        return false;
    }
    *installed = true;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn tracks_composition_lifecycle_and_guard_window() {
        let mut state = ImeCompositionState::new();
        assert!(!state.is_ime_key_event(false, 13, 1000.0));
        state.on_composition_start();
        assert!(state.is_ime_key_event(false, 13, 1000.0));
        state.on_composition_end(1000.0);
        assert!(state.is_ime_key_event(false, 13, 1000.0 + COMPOSITION_END_GUARD_MS - 1.0));
        assert!(!state.is_ime_key_event(false, 13, 1000.0 + COMPOSITION_END_GUARD_MS));
        state.on_composition_start();
        state.reset_ime_composition();
        assert!(!state.is_composing());
        assert!(state.is_ime_key_event(true, 13, 5000.0));
        assert!(state.is_ime_key_event(false, 229, 5000.0));
    }
}