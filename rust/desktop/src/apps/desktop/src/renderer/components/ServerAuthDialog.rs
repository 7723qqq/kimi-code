//! Port of `apps/desktop/src/renderer/components/ServerAuthDialog.vue` (84 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/ServerAuthDialog.vue";
pub const TS_LINES: usize = 84;

pub const TS_FUNCTIONS: &[&str] = &["canSubmit", "beginSubmit", "submitLabelKey"];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerAuthDialogState {
    pub credential: String,
    pub submitting: bool,
}

impl ServerAuthDialogState {
    pub fn can_submit(&self) -> bool {
        !self.credential.is_empty() && !self.submitting
    }

    pub fn submit(&mut self) -> Option<String> {
        self.begin_submit()
    }

    pub fn on_keydown(&mut self, key: &str) -> Option<String> {
        if is_submit_key(key) {
            self.submit()
        } else {
            None
        }
    }

    pub fn begin_submit(&mut self) -> Option<String> {
        if !self.can_submit() {
            return None;
        }
        self.submitting = true;
        Some(self.credential.clone())
    }

    pub fn submit_label_key(&self) -> &'static str {
        if self.submitting {
            "serverAuth.connecting"
        } else {
            "serverAuth.connect"
        }
    }
}

pub fn is_submit_key(key: &str) -> bool {
    key == "Enter"
}

pub fn server_auth_dialog_el(state: &ServerAuthDialogState, title: &str) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    let th = crate::packages::app_ui::src::theme::theme();
    let can_submit = state.can_submit();
    div()
        .w(px(360.0))
        .p(px(16.0))
        .rounded(px(12.0))
        .border_1()
        .border_color(th.line)
        .bg(th.bg)
        .flex()
        .flex_col()
        .gap(px(12.0))
        .child(div().text_sm().text_color(th.text_strong).child(title.to_string()))
        .child(
            div()
                .px(px(10.0))
                .py(px(6.0))
                .rounded(px(8.0))
                .border_1()
                .border_color(th.line)
                .bg(th.sidebar_bg)
                .text_xs()
                .text_color(th.text)
                .child("•".repeat(state.credential.len().min(32))),
        )
        .child(
            div()
                .px(px(12.0))
                .py(px(6.0))
                .rounded(px(8.0))
                .bg(if can_submit { th.send_bg } else { th.surface })
                .text_xs()
                .text_color(if can_submit { th.send_icon } else { th.faint })
                .child(state.submit_label_key()),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn guards_credential_submission() {
        let mut s = ServerAuthDialogState::default();
        assert!(!s.can_submit());
        assert_eq!(s.begin_submit(), None);
        s.credential = "secret".into();
        assert!(s.can_submit());
        assert_eq!(s.submit_label_key(), "serverAuth.connect");
        assert_eq!(s.begin_submit().as_deref(), Some("secret"));
        assert!(!s.can_submit());
        assert_eq!(s.submit_label_key(), "serverAuth.connecting");
        assert!(is_submit_key("Enter"));
        assert!(!is_submit_key("Escape"));
    }
}
