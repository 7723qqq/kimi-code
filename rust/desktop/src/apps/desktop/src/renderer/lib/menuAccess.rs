//! Port of `apps/desktop/src/renderer/lib/menuAccess.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/menuAccess.ts";
pub const TS_LINES: usize = 31;

pub fn focus_leaves_menu<T: PartialEq>(next_target: Option<&T>, triggers: &[&T]) -> bool {
    match next_target {
        None => true,
        Some(target) => !triggers.iter().any(|t| *t == target),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AltKeyEvent {
    pub key: String,
    pub alt_key: bool,
    pub ctrl_key: bool,
    pub meta_key: bool,
    pub shift_key: bool,
}

#[derive(Default, Debug)]
pub struct StandaloneAltTracker {
    pending: bool,
}

impl StandaloneAltTracker {
    pub fn keydown(&mut self, event: &AltKeyEvent) {
        if event.key == "Alt" {
            self.pending = !event.ctrl_key && !event.meta_key && !event.shift_key;
        } else if event.alt_key {
            self.pending = false;
        }
    }

    pub fn keyup(&mut self, event: &AltKeyEvent) -> bool {
        let standalone = event.key == "Alt" && self.pending && !event.ctrl_key && !event.meta_key && !event.shift_key;
        if event.key == "Alt" {
            self.pending = false;
        }
        standalone
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(key: &str, alt: bool, ctrl: bool, meta: bool, shift: bool) -> AltKeyEvent {
        AltKeyEvent { key: key.into(), alt_key: alt, ctrl_key: ctrl, meta_key: meta, shift_key: shift }
    }

    #[core::prelude::v1::test]
    fn focus_and_alt_tracker() {
        let a = 1;
        let b = 2;
        assert!(focus_leaves_menu::<i32>(None, &[]));
        assert!(!focus_leaves_menu(Some(&a), &[&a, &b]));
        assert!(focus_leaves_menu(Some(&a), &[&b]));
        let mut tracker = StandaloneAltTracker::default();
        tracker.keydown(&ev("Alt", true, false, false, false));
        assert!(tracker.keyup(&ev("Alt", true, false, false, false)));
        assert!(!tracker.keyup(&ev("Alt", true, false, false, false)));
        tracker.keydown(&ev("Alt", true, true, false, false));
        assert!(!tracker.keyup(&ev("Alt", true, false, false, false)));
        tracker.keydown(&ev("Alt", true, false, false, false));
        tracker.keydown(&ev("x", true, false, false, false));
        assert!(!tracker.keyup(&ev("Alt", true, false, false, false)));
    }
}