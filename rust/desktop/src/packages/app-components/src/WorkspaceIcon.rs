//! Port of `packages/app-components/src/WorkspaceIcon.vue` (59 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/WorkspaceIcon.vue";
pub const TS_LINES: usize = 59;

pub const TS_FUNCTIONS: &[&str] = &["statusDot"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn status_dot(state: &str, status_mode: &str) -> Option<&'static str> {
    if status_mode == "none" {
        return None;
    }
    match state {
        "failed" => Some("error"),
        "ready" => Some("ok"),
        "connecting" => Some("running"),
        "idle" => Some("idle"),
        _ => None,
    }
}

pub fn workspace_icon_el(glyph: &str, dot: Option<&str>, th: Theme) -> Div {
    let mut icon = div()
        .w(px(20.))
        .h(px(20.))
        .rounded(px(5.))
        .bg(th.sunken)
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(11.))
        .text_color(th.muted)
        .child(glyph.to_string());
    if let Some(d) = dot {
        let color = match d {
            "error" => th.danger,
            "ok" => th.success,
            "running" => th.accent,
            _ => th.faint,
        };
        icon = icon.child(div().w(px(5.)).h(px(5.)).rounded_full().bg(color));
    }
    icon
}


use crate::packages::app_core::src::lib::host_display::HostDisplayState;
use crate::packages::app_i18n::src::i18n::{t, Locale};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceIconState {
    pub host_id: Option<String>,
    pub size: Option<String>,
    pub status: String,
    pub display_state: HostDisplayState,
    pub display_name: Option<String>,
    pub locale: Locale,
}

impl Default for WorkspaceIconState {
    fn default() -> Self {
        Self {
            host_id: None,
            size: None,
            status: "all".into(),
            display_state: HostDisplayState::Local,
            display_name: None,
            locale: Locale::En,
        }
    }
}

impl WorkspaceIconState {
    pub fn dot(&self) -> Option<&'static str> {
        status_dot(self.display_state.as_str(), &self.status)
    }

    pub fn label(&self) -> Option<String> {
        let host_id = self.host_id.as_ref()?;
        let _ = host_id;
        let description = t(
            self.locale,
            &format!("workspace.hostState.{}", self.display_state.as_str()),
        )
        .to_string();
        if self.display_state == HostDisplayState::Missing {
            Some(description)
        } else {
            Some(format!(
                "{} · {}",
                self.display_name.clone().unwrap_or_default(),
                description
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn maps_host_display_state_to_workspace_status_dot() {
        assert_eq!(status_dot("ready", "none"), None);
        assert_eq!(status_dot("failed", "all"), Some("error"));
        assert_eq!(status_dot("ready", "all"), Some("ok"));
        assert_eq!(status_dot("connecting", "all"), Some("running"));
        assert_eq!(status_dot("idle", "all"), Some("idle"));
        assert_eq!(status_dot("local", "all"), None);
    }
}
