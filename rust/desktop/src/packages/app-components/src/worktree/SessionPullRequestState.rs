//! Port of `packages/app-components/src/worktree/SessionPullRequestState.vue` (32 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::worktree::session_directory_display::{
    pull_request_icon, pull_request_state_key, pull_request_state_label, PullRequestStateKey,
};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/worktree/SessionPullRequestState.vue";
pub const TS_LINES: usize = 32;

pub const TS_FUNCTIONS: &[&str] = &["badgeClass"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn badge_class(state_key: &str) -> String {
    format!("pr-{state_key}")
}

pub fn session_pull_request_state_el(state_key: &str, label: &str, th: Theme) -> Div {
    let (fg, bg) = match state_key {
        "open" => (th.success, th.success_soft),
        "merged" => (th.accent, th.accent_soft),
        "closed" => (th.danger, th.danger_soft),
        _ => (th.muted, th.hover),
    };
    div()
        .rounded(px(6.))
        .bg(bg)
        .px(px(6.))
        .py(px(1.))
        .text_size(px(11.))
        .text_color(fg)
        .child(label.to_string())
}

use crate::packages::app_i18n::src::i18n::{t, Locale};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionPullRequestState {
    pub state: String,
    pub locale: Locale,
}

impl SessionPullRequestState {
    pub fn new(state: &str, locale: Locale) -> Self {
        Self { state: state.to_string(), locale }
    }

    pub fn state_key(&self) -> PullRequestStateKey {
        pull_request_state_key(&self.state)
    }

    pub fn key_name(&self) -> &'static str {
        match self.state_key() {
            PullRequestStateKey::Open => "open",
            PullRequestStateKey::Closed => "closed",
            PullRequestStateKey::Merged => "merged",
            PullRequestStateKey::Draft => "draft",
            PullRequestStateKey::Unknown => "unknown",
        }
    }

    pub fn label(&self) -> String {
        let key = format!("worktreeSession.prState.{}", self.key_name());
        let translated = t(self.locale, &key);
        if !translated.is_empty() && translated != key {
            translated.to_string()
        } else {
            pull_request_state_label(&self.state).to_string()
        }
    }

    pub fn badge_class(&self) -> String {
        badge_class(self.key_name())
    }

    pub fn icon(&self) -> &'static str {
        pull_request_icon(&self.state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn formats_pr_state_badge_class() {
        assert_eq!(badge_class("merged"), "pr-merged");
        assert_eq!(badge_class("open"), "pr-open");
    }
}
