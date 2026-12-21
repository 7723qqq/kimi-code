//! Port of `packages/app-client/src/composables/useComposerAutoFocus.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useComposerAutoFocus.ts";
pub const TS_LINES: usize = 52;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FocusElementInfo {
    pub tag_name: String,
    pub is_content_editable: bool,
}

pub fn is_text_entry(el: Option<&FocusElementInfo>) -> bool {
    match el {
        None => false,
        Some(e) => e.tag_name == "INPUT" || e.tag_name == "TEXTAREA" || e.is_content_editable,
    }
}

pub trait ComposerFocusHandle {
    fn focus(&self);
}

pub struct ComposerAutoFocusState {
    pub focus_pending: bool,
    pub started: bool,
}

impl ComposerAutoFocusState {
    pub fn new() -> Self {
        Self { focus_pending: false, started: false }
    }

    pub fn on_session_id_changed(&mut self, mobile: bool) {
        if mobile {
            return;
        }
        self.focus_pending = true;
    }

    pub fn try_focus(
        &mut self,
        docked: Option<&dyn ComposerFocusHandle>,
        empty: Option<&dyn ComposerFocusHandle>,
        starting: bool,
        before: Option<&FocusElementInfo>,
        active_after: impl Fn() -> Option<FocusElementInfo>,
    ) {
        let _ = starting;
        if !self.focus_pending {
            return;
        }
        let Some(composer) = docked.or(empty) else { return };
        if is_text_entry(before) {
            self.focus_pending = false;
            return;
        }
        composer.focus();
        let after = active_after();
        if after != before.cloned() {
            self.focus_pending = false;
        }
    }
}

impl Default for ComposerAutoFocusState {
    fn default() -> Self { Self::new() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    struct Handle<'a>(&'a Cell<u32>);
    impl ComposerFocusHandle for Handle<'_> {
        fn focus(&self) { self.0.set(self.0.get() + 1); }
    }

    #[core::prelude::v1::test]
    fn focuses_once_when_not_in_text_entry() {
        let count = Cell::new(0);
        let h = Handle(&count);
        let mut state = ComposerAutoFocusState::new();
        state.on_session_id_changed(false);
        let input = FocusElementInfo { tag_name: "INPUT".into(), is_content_editable: false };
        state.try_focus(Some(&h), None, false, Some(&input), || None);
        assert_eq!(count.get(), 0);
        assert!(!state.focus_pending);
        state.on_session_id_changed(true);
        assert!(!state.focus_pending);
        state.on_session_id_changed(false);
        let button = FocusElementInfo { tag_name: "BUTTON".into(), is_content_editable: false };
        state.try_focus(Some(&h), None, false, Some(&button), || None);
        assert_eq!(count.get(), 1);
        assert!(!state.focus_pending);
    }
}