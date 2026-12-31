//! Port of `packages/app-components/src/chat/useAnimatedFoldBody.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-components/src/chat/useAnimatedFoldBody.ts";
pub const TS_LINES: usize = 41;

pub const TS_FUNCTIONS: &[&str] = &["useAnimatedFoldBody"];

pub const UNMOUNT_DELAY_MS: u64 = 200;

/// State machine of `useAnimatedFoldBody` (Vue refs + double-rAF + 200ms timer).
pub struct AnimatedFoldBody {
    body_mounted: bool,
    body_open: bool,
    unmount_timer: Option<u64>,
    pending_frames: u8,
    next_timer_id: u64,
}

impl AnimatedFoldBody {
    pub fn new(effective_open: bool) -> Self {
        Self {
            body_mounted: effective_open,
            body_open: effective_open,
            unmount_timer: None,
            pending_frames: 0,
            next_timer_id: 0,
        }
    }

    pub fn body_mounted(&self) -> bool {
        self.body_mounted
    }

    pub fn body_open(&self) -> bool {
        self.body_open
    }

    pub fn unmount_timer(&self) -> Option<u64> {
        self.unmount_timer
    }

    pub fn pending_frames(&self) -> u8 {
        self.pending_frames
    }

    pub fn set_effective_open(&mut self, now_open: bool) {
        if now_open {
            self.unmount_timer = None;
            if self.body_mounted {
                self.body_open = true;
                return;
            }
            self.body_mounted = true;
            self.pending_frames = 2;
            return;
        }
        self.body_open = false;
        self.next_timer_id += 1;
        self.unmount_timer = Some(self.next_timer_id);
    }

    pub fn on_animation_frame(&mut self, effective_open: bool) {
        if self.pending_frames == 0 {
            return;
        }
        self.pending_frames -= 1;
        if self.pending_frames == 0 && effective_open {
            self.body_open = true;
        }
    }

    pub fn on_unmount_timeout(&mut self, timer_id: u64) {
        if self.unmount_timer == Some(timer_id) {
            self.unmount_timer = None;
            self.body_mounted = false;
        }
    }

    pub fn on_before_unmount(&mut self) {
        self.unmount_timer = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn starts_from_the_effective_open_state() {
        let open = AnimatedFoldBody::new(true);
        assert!(open.body_mounted() && open.body_open());
        let closed = AnimatedFoldBody::new(false);
        assert!(!closed.body_mounted() && !closed.body_open());
        assert_eq!(closed.unmount_timer(), None);
        assert_eq!(closed.pending_frames(), 0);
    }

    #[core::prelude::v1::test]
    fn mounts_on_open_waits_two_frames_and_unmounts_after_timer() {
        let mut state = AnimatedFoldBody::new(false);
        state.set_effective_open(true);
        assert!(state.body_mounted());
        assert!(!state.body_open());
        assert_eq!(state.pending_frames(), 2);
        state.on_animation_frame(true);
        assert_eq!(state.pending_frames(), 1);
        assert!(!state.body_open());
        state.on_animation_frame(true);
        assert_eq!(state.pending_frames(), 0);
        assert!(state.body_open());

        state.set_effective_open(false);
        assert!(!state.body_open());
        let timer = state.unmount_timer().unwrap();
        assert!(state.body_mounted());
        state.on_unmount_timeout(timer);
        assert!(!state.body_mounted());
        assert_eq!(state.unmount_timer(), None);
    }

    #[core::prelude::v1::test]
    fn cancels_timer_when_reopened_and_skips_frame_open_when_closed() {
        let mut state = AnimatedFoldBody::new(true);
        state.set_effective_open(false);
        let timer = state.unmount_timer().unwrap();
        state.set_effective_open(true);
        assert_eq!(state.unmount_timer(), None);
        state.on_unmount_timeout(timer);
        assert!(state.body_mounted());
        assert!(state.body_open());

        let mut state = AnimatedFoldBody::new(false);
        state.set_effective_open(true);
        state.on_animation_frame(false);
        state.on_animation_frame(false);
        assert!(state.body_mounted());
        assert!(!state.body_open());

        let mut state = AnimatedFoldBody::new(true);
        state.set_effective_open(false);
        let timer = state.unmount_timer().unwrap();
        state.on_before_unmount();
        assert_eq!(state.unmount_timer(), None);
        state.on_unmount_timeout(timer);
        assert!(state.body_mounted());
    }
}
