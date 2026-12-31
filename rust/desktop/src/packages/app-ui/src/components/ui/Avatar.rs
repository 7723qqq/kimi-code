//! Port of `packages/app-ui/src/components/ui/Avatar.vue` (52 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/Avatar.vue";
pub const TS_LINES: usize = 52;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, PartialEq)]
pub struct Props {
    pub src: String,
    pub size: String,
    pub shape: String,
    pub fallbackIcon: String,
}

impl Default for Props {
    fn default() -> Self {
        Self {
            src: String::new(),
            size: "md".to_string(),
            shape: "square".to_string(),
            fallbackIcon: "user".to_string(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AvatarState {
    pub load_failed: bool,
    last_src: String,
    has_last_src: bool,
}

impl AvatarState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn watch_src(&mut self, src: &str) {
        if !self.has_last_src || self.last_src != src {
            self.load_failed = false;
            self.last_src = src.to_string();
            self.has_last_src = true;
        }
    }

    pub fn on_error(&mut self) {
        self.load_failed = true;
    }

    pub fn show_image(&self) -> bool {
        !self.load_failed
    }
}

impl Props {
    pub fn classes(&self) -> String {
        format!("ui-avatar ui-avatar--{} ui-avatar--{}", self.size, self.shape)
    }

    pub fn fallback_icon(&self) -> &str {
        if self.fallbackIcon.is_empty() {
            "user"
        } else {
            &self.fallbackIcon
        }
    }

    pub fn avatar_el(&self, content: impl IntoElement) -> AnyElement {
        div()
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .when(self.shape == "circle", |el| el.rounded_full())
            .child(content)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn defaults_match_vue_props() {
        let props = Props::default();
        assert_eq!(props.size, "md");
        assert_eq!(props.shape, "square");
        assert_eq!(props.fallback_icon(), "user");
        assert_eq!(props.classes(), "ui-avatar ui-avatar--md ui-avatar--square");
    }

    #[core::prelude::v1::test]
    fn source_change_resets_load_failure() {
        let mut state = AvatarState::new();
        state.watch_src("a.png");
        state.on_error();
        assert!(!state.show_image());
        state.watch_src("a.png");
        assert!(!state.show_image());
        state.watch_src("b.png");
        assert!(state.show_image());
        assert!(!state.load_failed);
    }
}
