//! Port of packages/app-ui/src/components/ui/useToastTimer.ts (timer state machine).

pub const TOUCH_DURATION_BONUS_MS: f64 = 5000.0;

#[derive(Clone, Debug, PartialEq)]
pub struct ToastTimer {
    active: bool,
    deadline: f64,
    remaining: Option<f64>,
}

pub fn use_toast_timer(duration_ms: f64, touch: bool, now: f64) -> ToastTimer {
    ToastTimer::new(duration_ms, touch, now)
}

impl ToastTimer {
    pub fn run(&mut self, duration_ms: f64, touch: bool, now: f64) {
        *self = Self::new(duration_ms, touch, now);
    }
    pub fn initial_delay_ms(duration_ms: f64, touch: bool) -> Option<f64> {
        if duration_ms > 0.0 {
            Some(duration_ms + if touch { TOUCH_DURATION_BONUS_MS } else { 0.0 })
        } else {
            None
        }
    }

    pub fn new(duration_ms: f64, touch: bool, now: f64) -> Self {
        match Self::initial_delay_ms(duration_ms, touch) {
            Some(delay) => Self { active: true, deadline: now + delay, remaining: None },
            None => Self { active: false, deadline: 0.0, remaining: None },
        }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn is_paused(&self) -> bool {
        !self.active && self.remaining.is_some()
    }

    pub fn deadline(&self) -> Option<f64> {
        self.active.then_some(self.deadline)
    }

    pub fn pause(&mut self, now: f64) -> Option<f64> {
        if !self.active {
            return None;
        }
        self.active = false;
        let remaining = (self.deadline - now).max(0.0);
        self.remaining = Some(remaining);
        Some(remaining)
    }

    pub fn resume(&mut self, now: f64) -> Option<f64> {
        if self.active {
            return None;
        }
        let remaining = self.remaining.take()?;
        self.active = true;
        self.deadline = now + remaining;
        Some(remaining)
    }

    pub fn dispose(&mut self) {
        self.active = false;
        self.remaining = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn adds_touch_bonus_and_ignores_non_positive_duration() {
        assert_eq!(ToastTimer::initial_delay_ms(3000.0, false), Some(3000.0));
        assert_eq!(
            ToastTimer::initial_delay_ms(3000.0, true),
            Some(3000.0 + TOUCH_DURATION_BONUS_MS)
        );
        assert_eq!(ToastTimer::initial_delay_ms(0.0, true), None);
        let timer = ToastTimer::new(0.0, false, 100.0);
        assert!(!timer.is_active());
        assert_eq!(timer.deadline(), None);
    }

    #[core::prelude::v1::test]
    fn pauses_resumes_and_disposes() {
        let mut timer = ToastTimer::new(3000.0, false, 1000.0);
        assert!(timer.is_active());
        assert_eq!(timer.deadline(), Some(4000.0));
        assert_eq!(timer.pause(2500.0), Some(1500.0));
        assert!(timer.is_paused());
        assert_eq!(timer.pause(2600.0), None);
        assert_eq!(timer.resume(5000.0), Some(1500.0));
        assert!(timer.is_active());
        assert_eq!(timer.deadline(), Some(6500.0));
        assert_eq!(timer.resume(5100.0), None);
        timer.dispose();
        assert!(!timer.is_active());
        assert!(!timer.is_paused());
        assert_eq!(timer.resume(6000.0), None);
    }

    #[core::prelude::v1::test]
    fn clamps_remaining_to_zero_when_paused_late() {
        let mut timer = ToastTimer::new(100.0, false, 0.0);
        assert_eq!(timer.pause(500.0), Some(0.0));
        assert_eq!(timer.resume(600.0), Some(0.0));
        assert_eq!(timer.deadline(), Some(600.0));
    }
}