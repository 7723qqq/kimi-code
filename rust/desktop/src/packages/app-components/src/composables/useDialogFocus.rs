//! Port of `packages/app-components/src/composables/useDialogFocus.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-components/src/composables/useDialogFocus.ts";
pub const TS_LINES: usize = 30;

pub trait Focusable {
    fn focus(&self) -> bool;
    fn is_connected(&self) -> bool;
}

#[derive(Default)]
pub struct DialogFocusController {
    previously_focused: Option<String>,
}

impl DialogFocusController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn on_mounted(
        &mut self,
        active_element: Option<&str>,
        initial_focus: Option<&dyn Focusable>,
        dialog: Option<&dyn Focusable>,
    ) {
        self.previously_focused = active_element.map(str::to_string);
        let target = initial_focus.or(dialog);
        if let Some(target) = target {
            let _ = target.focus();
        }
    }

    pub fn on_before_unmount<'a>(&mut self, lookup: impl Fn(&str) -> Option<Box<dyn Focusable + 'a>>) {
        let Some(id) = self.previously_focused.take() else { return };
        if let Some(el) = lookup(&id) {
            if el.is_connected() {
                let _ = el.focus();
            }
        }
    }

    pub fn previously_focused(&self) -> Option<&str> {
        self.previously_focused.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct El<'a> { focused: &'a Cell<bool>, connected: bool }
    impl Focusable for El<'_> {
        fn focus(&self) -> bool { self.focused.set(true); true }
        fn is_connected(&self) -> bool { self.connected }
    }

    #[core::prelude::v1::test]
    fn focuses_initial_target_and_restores_previous() {
        let prev = Cell::new(false);
        let dialog = Cell::new(false);
        let mut ctrl = DialogFocusController::new();
        let initial = El { focused: &prev, connected: true };
        let dlg = El { focused: &dialog, connected: true };
        ctrl.on_mounted(Some("prev"), Some(&initial), Some(&dlg));
        assert!(prev.get());
        assert!(!dialog.get());
        let next = Cell::new(false);
        ctrl.on_before_unmount(|id| -> Option<Box<dyn Focusable + '_>> {
            if id == "prev" {
                struct Owned<'a>(&'a Cell<bool>);
                impl Focusable for Owned<'_> {
                    fn focus(&self) -> bool { self.0.set(true); true }
                    fn is_connected(&self) -> bool { true }
                }
                Some(Box::new(Owned(&next)))
            } else { None }
        });
        assert!(next.get());
        assert!(ctrl.previously_focused().is_none());
    }
}