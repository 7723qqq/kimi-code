//! Port of packages/app-client/src/client/useTaskClock.ts (timer state).

pub const MAX_SAFE_INTEGER: u64 = 9_007_199_254_740_991;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TaskClock {
    running: bool,
    tick: u64,
    disposed: bool,
}

impl TaskClock {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn has_running(&self) -> bool {
        self.running
    }

    pub fn tick(&self) -> u64 {
        self.tick
    }

    pub fn is_disposed(&self) -> bool {
        self.disposed
    }

    pub fn update_has_running(&mut self, has_running: bool) -> bool {
        if self.running == has_running {
            return false;
        }
        self.running = has_running;
        true
    }

    pub fn advance(&mut self, page_visible: bool) {
        if self.disposed || !self.running || !page_visible {
            return;
        }
        self.tick = (self.tick + 1) % MAX_SAFE_INTEGER;
    }

    pub fn dispose(&mut self) {
        if self.disposed {
            return;
        }
        self.disposed = true;
        self.running = false;
    }
}

pub fn use_task_clock() -> TaskClock {
    TaskClock::new()
}

#[cfg(test)]
mod tests {
    use super::TaskClock;

    #[core::prelude::v1::test]
    fn ticks_only_while_running_visible_and_not_disposed() {
        let mut clock = TaskClock::new();
        clock.advance(true);
        assert_eq!(clock.tick(), 0);
        assert!(clock.update_has_running(true));
        assert!(!clock.update_has_running(true));
        clock.advance(false);
        assert_eq!(clock.tick(), 0);
        clock.advance(true);
        assert_eq!(clock.tick(), 1);
        clock.update_has_running(false);
        clock.advance(true);
        assert_eq!(clock.tick(), 1);
        clock.update_has_running(true);
        clock.dispose();
        clock.dispose();
        clock.advance(true);
        assert_eq!(clock.tick(), 1);
        assert!(clock.is_disposed());
    }
}