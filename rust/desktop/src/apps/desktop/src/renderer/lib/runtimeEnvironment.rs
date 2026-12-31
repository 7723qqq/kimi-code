//! Port of `apps/desktop/src/renderer/lib/runtimeEnvironment.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/runtimeEnvironment.ts";
pub const TS_LINES: usize = 21;

pub const TS_FUNCTIONS: &[&str] = &["createRuntimeEnvironmentVersionTrigger"];

pub struct RuntimeEnvironmentVersionTrigger {
    clicks: u32,
    last_click: f64,
    opening: bool,
}

impl Default for RuntimeEnvironmentVersionTrigger {
    fn default() -> Self {
        Self { clicks: 0, last_click: f64::NEG_INFINITY, opening: false }
    }
}

impl RuntimeEnvironmentVersionTrigger {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn click<T, E>(
        &mut self,
        now: f64,
        trigger: impl FnOnce() -> Result<T, E>,
    ) -> Result<Option<T>, E> {
        self.clicks = if now - self.last_click > 2_000.0 { 1 } else { self.clicks + 1 };
        self.last_click = now;
        if self.clicks < 10 || self.opening {
            return Ok(None);
        }
        self.clicks = 0;
        self.opening = true;
        let result = trigger();
        self.opening = false;
        result.map(Some)
    }
}

pub fn create_runtime_environment_version_trigger() -> RuntimeEnvironmentVersionTrigger {
    RuntimeEnvironmentVersionTrigger::new()
}

#[cfg(test)]
mod tests {
    use super::RuntimeEnvironmentVersionTrigger;

    #[test]
    fn fires_on_tenth_click_within_window() {
        let mut trigger = RuntimeEnvironmentVersionTrigger::new();
        let mut fired = 0;
        for i in 0..9 {
            let out = trigger.click(i as f64 * 100.0, || -> Result<(), ()> {
                fired += 1;
                Ok(())
            });
            assert_eq!(out, Ok(None));
        }
        let out = trigger.click(900.0, || -> Result<i32, ()> {
            fired += 1;
            Ok(7)
        });
        assert_eq!(out, Ok(Some(7)));
        assert_eq!(fired, 1);
    }

    #[test]
    fn resets_count_after_gap() {
        let mut t = RuntimeEnvironmentVersionTrigger::new();
        for _ in 0..9 {
            let _ = t.click(0.0, || Ok::<(), ()>(()));
        }
        let _ = t.click(3_000.0, || Ok::<(), ()>(()));
        let out = t.click(3_100.0, || Ok::<i32, ()>(5));
        assert_eq!(out, Ok(None));
    }
}