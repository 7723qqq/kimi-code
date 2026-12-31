//! Port of `packages/app-components/src/HostNotice.vue` (125 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/HostNotice.vue";
pub const TS_LINES: usize = 125;

pub const TS_FUNCTIONS: &[&str] = &["effectiveState", "isVisible", "iconName", "firstErrorLine"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn effective_state<'a>(display_state: &'a str, has_error_or_failure: bool) -> &'a str {
    if display_state == "connecting" && has_error_or_failure {
        "failed"
    } else {
        display_state
    }
}

pub fn is_visible(state: &str) -> bool {
    matches!(state, "disabled" | "missing" | "failed")
}

pub fn icon_name(state: &str) -> &'static str {
    if state == "failed" {
        "alert-triangle"
    } else {
        "server"
    }
}

pub fn first_error_line(error: &str) -> &str {
    error.split('\n').next().unwrap_or("")
}

pub fn host_notice_el(state: &str, message: &str, th: Theme) -> Div {
    if !is_visible(state) {
        return div();
    }
    let is_fail = state == "failed";
    div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(if is_fail { th.danger_bd } else { th.warning_bd })
        .bg(if is_fail { th.danger_soft } else { th.warning_soft })
        .px(px(10.))
        .py(px(6.))
        .text_size(px(12.))
        .text_color(if is_fail { th.danger } else { th.warning })
        .child(first_error_line(message).to_string())
}


use crate::packages::app_components::src::composables::useHostFailureText::{
    host_failure_hint, host_failure_label, Translator,
};
use crate::packages::app_i18n::src::i18n::{t, Locale};
use std::collections::HashMap;

struct LocaleTranslator(Locale);

impl Translator for LocaleTranslator {
    fn t(&self, key: &str, params: Option<&HashMap<String, String>>) -> String {
        let template = t(self.0, key);
        let Some(params) = params else {
            return template.to_string();
        };
        let mut out = template.to_string();
        for (name, value) in params {
            out = out.replace(&format!("{{{name}}}"), value);
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostNoticeEvent {
    Reconnect(String),
    OpenSettings(Option<String>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct HostNoticeState {
    pub host_id: Option<String>,
    pub display_state: String,
    pub host_name: Option<String>,
    pub host_address: Option<String>,
    pub connect_error: Option<String>,
    pub connect_failure: Option<String>,
    pub remote_version: Option<String>,
    pub connecting: bool,
    pub locale: Locale,
    pub events: Vec<HostNoticeEvent>,
}

impl Default for HostNoticeState {
    fn default() -> Self {
        Self {
            host_id: None,
            display_state: "local".into(),
            host_name: None,
            host_address: None,
            connect_error: None,
            connect_failure: None,
            remote_version: None,
            connecting: false,
            locale: Locale::En,
            events: Vec::new(),
        }
    }
}

impl HostNoticeState {
    pub fn retrying(&self) -> bool {
        self.display_state == "connecting"
            && (self.connect_error.is_some() || self.connect_failure.is_some())
    }

    pub fn state(&self) -> &str {
        if self.retrying() {
            "failed"
        } else {
            self.display_state.as_str()
        }
    }

    pub fn visible(&self) -> bool {
        is_visible(self.state())
    }

    pub fn name(&self) -> String {
        self.host_name.clone().unwrap_or_default()
    }

    pub fn failure(&self) -> String {
        let tr = LocaleTranslator(self.locale);
        host_failure_label(
            &tr,
            self.connect_failure.as_deref(),
            self.remote_version.as_deref(),
        )
    }

    pub fn failure_title(&self) -> String {
        let tr = LocaleTranslator(self.locale);
        let hint = host_failure_hint(
            &tr,
            self.connect_failure.as_deref(),
            self.host_address.as_deref(),
            Some(self.name().as_str()),
        );
        [Some(hint), self.connect_error.clone()]
            .into_iter()
            .flatten()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n")
    }

    pub fn reconnect(&mut self) -> bool {
        let Some(host_id) = self.host_id.clone() else {
            return false;
        };
        self.events.push(HostNoticeEvent::Reconnect(host_id));
        true
    }

    pub fn open_settings(&mut self) -> bool {
        self.events.push(HostNoticeEvent::OpenSettings(self.host_id.clone()));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn promotes_retrying_state_to_failed_notice() {
        assert_eq!(effective_state("connecting", true), "failed");
        assert_eq!(effective_state("connecting", false), "connecting");
        assert!(is_visible("failed"));
        assert!(!is_visible("ready"));
        assert_eq!(icon_name("failed"), "alert-triangle");
        assert_eq!(first_error_line("line1\nline2"), "line1");
    }
}
