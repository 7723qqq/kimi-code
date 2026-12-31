//! Port of packages/app-client/src/composables/useEscInterrupt.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

pub const ESC_INTERRUPT_WINDOW_MS: i64 = 2000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EscPressOutcome {
    Ignored,
    Armed,
    Interrupt,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EscInterruptState {
    armed: bool,
    deadline_ms: i64,
}

impl EscInterruptState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_armed(&self) -> bool {
        self.armed
    }

    pub fn deadline_ms(&self) -> i64 {
        self.deadline_ms
    }

    pub fn reset(&mut self) {
        self.armed = false;
        self.deadline_ms = 0;
    }

    /// Pressing Esc while idle arms a 2s double-press window; a second press
    /// inside the window fires an interrupt. Presses while not working are
    /// ignored without resetting the armed state (matching the TS early return).
    pub fn press(&mut self, working: bool, now_ms: i64) -> EscPressOutcome {
        if !working {
            return EscPressOutcome::Ignored;
        }
        if self.armed && now_ms < self.deadline_ms {
            self.reset();
            return EscPressOutcome::Interrupt;
        }
        self.reset();
        self.armed = true;
        self.deadline_ms = now_ms + ESC_INTERRUPT_WINDOW_MS;
        EscPressOutcome::Armed
    }
}

pub fn use_esc_interrupt() -> EscInterruptState {
    EscInterruptState::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn double_press_within_window_interrupts() {
        let mut state = EscInterruptState::new();
        assert_eq!(state.press(false, 100), EscPressOutcome::Ignored);
        assert!(!state.is_armed());
        assert_eq!(state.press(true, 100), EscPressOutcome::Armed);
        assert!(state.is_armed());
        assert_eq!(state.deadline_ms(), 100 + ESC_INTERRUPT_WINDOW_MS);
        assert_eq!(state.press(false, 200), EscPressOutcome::Ignored);
        assert_eq!(state.press(true, 2099), EscPressOutcome::Interrupt);
        assert!(!state.is_armed());
    }

    #[core::prelude::v1::test]
    fn expired_window_rearms_instead_of_interrupting() {
        let mut state = EscInterruptState::new();
        assert_eq!(state.press(true, 0), EscPressOutcome::Armed);
        assert_eq!(state.press(true, 2000), EscPressOutcome::Armed);
        assert_eq!(state.deadline_ms(), 4000);
        assert_eq!(state.press(true, 3999), EscPressOutcome::Interrupt);
        state.reset();
        assert!(!state.is_armed());
    }
}