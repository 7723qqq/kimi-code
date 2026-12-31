#[derive(Debug, Clone, PartialEq)]
pub struct PointerTracker {
    prev_x: f64,
    prev_y: f64,
    cur_x: f64,
    cur_y: f64,
    armed: bool,
}

impl Default for PointerTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl PointerTracker {
    pub fn new() -> Self {
        Self { prev_x: -1.0, prev_y: -1.0, cur_x: -1.0, cur_y: -1.0, armed: false }
    }

    pub fn invalidate_pointer_position(&mut self) {
        self.prev_x = -1.0;
        self.prev_y = -1.0;
        self.cur_x = -1.0;
        self.cur_y = -1.0;
        self.armed = false;
    }

    pub fn on_move(&mut self, client_x: f64, client_y: f64) {
        let had_baseline = self.cur_x >= 0.0;
        self.prev_x = self.cur_x;
        self.prev_y = self.cur_y;
        self.cur_x = client_x;
        self.cur_y = client_y;
        if had_baseline && (self.cur_x != self.prev_x || self.cur_y != self.prev_y) {
            self.armed = true;
        }
    }

    pub fn is_synthetic_pointer_move(&self, client_x: f64, client_y: f64) -> bool {
        if !self.armed {
            return true;
        }
        client_x == self.prev_x && client_y == self.prev_y
    }

    pub fn last_pointer_position(&self) -> (f64, f64) {
        (self.cur_x, self.cur_y)
    }
}

pub fn ensure_pointer_tracking(installed: &mut bool) -> bool {
    if *installed {
        return false;
    }
    *installed = true;
    true
}

#[cfg(test)]
mod tests {
    use super::PointerTracker;

    #[core::prelude::v1::test]
    fn ignores_first_move_and_synthetic_previous_position() {
        let mut tracker = PointerTracker::new();
        assert!(tracker.is_synthetic_pointer_move(10.0, 10.0));
        tracker.on_move(10.0, 10.0);
        assert_eq!(tracker.last_pointer_position(), (10.0, 10.0));
        assert!(tracker.is_synthetic_pointer_move(10.0, 10.0));
        tracker.on_move(20.0, 10.0);
        assert!(!tracker.is_synthetic_pointer_move(20.0, 10.0));
        assert!(tracker.is_synthetic_pointer_move(10.0, 10.0));
    }

    #[core::prelude::v1::test]
    fn invalidation_resets_baseline_and_arming() {
        let mut tracker = PointerTracker::new();
        tracker.on_move(1.0, 1.0);
        tracker.on_move(2.0, 2.0);
        assert!(tracker.is_synthetic_pointer_move(1.0, 1.0));
        assert!(!tracker.is_synthetic_pointer_move(2.0, 2.0));
        tracker.invalidate_pointer_position();
        assert_eq!(tracker.last_pointer_position(), (-1.0, -1.0));
        assert!(tracker.is_synthetic_pointer_move(1.0, 1.0));
    }
}