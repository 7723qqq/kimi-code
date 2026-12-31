//! Port of packages/app-core/src/lib/rivePlayback.ts (window/visibility gating).

pub trait RivePlaybackLike {
    fn play(&mut self);
    fn pause(&mut self);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RivePlaybackGate {
    page_visible: bool,
    in_view: bool,
    paused: bool,
}

impl RivePlaybackGate {
    pub fn new(page_hidden: bool) -> Self {
        Self { page_visible: !page_hidden, in_view: true, paused: false }
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn is_page_visible(&self) -> bool {
        self.page_visible
    }

    pub fn is_in_view(&self) -> bool {
        self.in_view
    }

    pub fn apply(&mut self, rive: &mut dyn RivePlaybackLike) {
        let should_pause = !self.page_visible || !self.in_view;
        if should_pause == self.paused {
            return;
        }
        self.paused = should_pause;
        if self.paused {
            rive.pause();
        } else {
            rive.play();
        }
    }

    pub fn on_visibility_change(&mut self, page_hidden: bool, rive: &mut dyn RivePlaybackLike) {
        self.page_visible = !page_hidden;
        self.apply(rive);
    }

    pub fn on_intersection_change(&mut self, in_view: bool, rive: &mut dyn RivePlaybackLike) {
        self.in_view = in_view;
        self.apply(rive);
    }
}

pub fn bind_rive_playback(page_hidden: bool) -> RivePlaybackGate {
    RivePlaybackGate::new(page_hidden)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct FakeRive {
        plays: usize,
        pauses: usize,
    }

    impl RivePlaybackLike for FakeRive {
        fn play(&mut self) {
            self.plays += 1;
        }
        fn pause(&mut self) {
            self.pauses += 1;
        }
    }

    #[core::prelude::v1::test]
    fn pauses_only_on_visibility_or_viewport_transitions() {
        let mut gate = RivePlaybackGate::new(false);
        let mut rive = FakeRive::default();
        gate.apply(&mut rive);
        assert_eq!((rive.plays, rive.pauses), (0, 0));
        assert!(!gate.is_paused());

        gate.on_visibility_change(true, &mut rive);
        assert_eq!((rive.plays, rive.pauses), (0, 1));
        assert!(gate.is_paused());
        gate.on_visibility_change(true, &mut rive);
        assert_eq!((rive.plays, rive.pauses), (0, 1));
        gate.on_intersection_change(false, &mut rive);
        assert_eq!((rive.plays, rive.pauses), (0, 1));

        gate.on_visibility_change(false, &mut rive);
        assert_eq!((rive.plays, rive.pauses), (0, 1));
        gate.on_intersection_change(true, &mut rive);
        assert_eq!((rive.plays, rive.pauses), (1, 1));
        assert!(!gate.is_paused());
        gate.on_intersection_change(false, &mut rive);
        assert_eq!((rive.plays, rive.pauses), (1, 2));
    }

    #[core::prelude::v1::test]
    fn starts_paused_when_page_is_hidden() {
        let mut gate = RivePlaybackGate::new(true);
        let mut rive = FakeRive::default();
        gate.apply(&mut rive);
        assert_eq!((rive.plays, rive.pauses), (0, 1));
        gate.on_visibility_change(false, &mut rive);
        assert_eq!((rive.plays, rive.pauses), (1, 1));
    }
}