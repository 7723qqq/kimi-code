//! Port of `packages/app-ui/src/components/ui/Toast.vue` (301 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::packages::app_ui::src::components::ui::toastTypes::{ToastLayout, ToastOptions, ToastVariant};
use crate::packages::app_ui::src::components::ui::use_toast_timer::ToastTimer;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/Toast.vue";
pub const TS_LINES: usize = 301;

pub const TS_FUNCTIONS: &[&str] = &[
    "dismiss",
    "resume",
    "toggleDetails",
    "copyText",
    "copyDetails",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const COPIED_RESET_MS: f64 = 1400.0;
pub const BAR_DEFAULT_DURATION_MS: f64 = 8000.0;
pub const DANGER_DEFAULT_DURATION_MS: f64 = 12000.0;
pub const CARD_DEFAULT_DURATION_MS: f64 = 6000.0;

#[derive(Clone, Debug, PartialEq)]
pub struct CopiedState {
    pub copied: bool,
    pub timer_deadline: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToastState {
    pub details_open: bool,
    pub copied: bool,
    pub copied_timer_deadline: Option<f64>,
    pub timer: ToastTimer,
    pub last_copied: Option<String>,
}

impl ToastState {
    pub fn new(props: &ToastOptions, now: f64, touch: bool) -> Self {
        let duration = toast_duration_ms(props);
        Self {
            details_open: false,
            copied: false,
            copied_timer_deadline: None,
            timer: ToastTimer::new(duration, touch, now),
            last_copied: None,
        }
    }

    pub fn dismiss(&self, emit_close: impl FnOnce()) {
        emit_close();
    }

    pub fn resume(&mut self, now: f64) -> Option<f64> {
        if self.details_open {
            return None;
        }
        self.timer.resume(now)
    }

    pub fn toggle_details(&mut self, now: f64) {
        self.details_open = !self.details_open;
        if self.details_open {
            self.timer.pause(now);
        } else {
            self.resume(now);
        }
    }

    pub fn copy_text(
        &mut self,
        text: impl Into<String>,
        now: f64,
        copy: impl FnOnce(&str) -> bool,
    ) -> bool {
        let text = text.into();
        if !copy(&text) {
            return false;
        }
        self.copied = true;
        self.copied_timer_deadline = Some(now + COPIED_RESET_MS);
        self.last_copied = Some(text);
        true
    }

    pub fn copy_details(
        &mut self,
        props: &ToastOptions,
        locale: Locale,
        now: f64,
        copy: impl FnOnce(&str) -> bool,
    ) -> bool {
        let text = toast_details_text(props, locale);
        self.copy_text(text, now, copy)
    }

    pub fn tick(&mut self, now: f64) {
        if let Some(deadline) = self.copied_timer_deadline {
            if now >= deadline {
                self.copied = false;
                self.copied_timer_deadline = None;
            }
        }
    }

    pub fn should_close(&self, now: f64) -> bool {
        self.timer.deadline().is_some_and(|deadline| now >= deadline)
    }

    pub fn on_unmount(&mut self) {
        self.copied_timer_deadline = None;
    }
}

pub fn toast_duration_ms(props: &ToastOptions) -> f64 {
    props.duration.unwrap_or_else(|| match props.layout.unwrap_or(ToastLayout::Card) {
        ToastLayout::Bar => BAR_DEFAULT_DURATION_MS,
        ToastLayout::Card => {
            if props.variant.unwrap_or(ToastVariant::Info) == ToastVariant::Danger {
                DANGER_DEFAULT_DURATION_MS
            } else {
                CARD_DEFAULT_DURATION_MS
            }
        }
    })
}

pub fn toast_classes(props: &ToastOptions) -> Vec<String> {
    let layout = match props.layout.unwrap_or(ToastLayout::Card) {
        ToastLayout::Card => "card",
        ToastLayout::Bar => "bar",
    };
    let variant = match props.variant.unwrap_or(ToastVariant::Info) {
        ToastVariant::Info => "info",
        ToastVariant::Success => "success",
        ToastVariant::Warning => "warning",
        ToastVariant::Danger => "danger",
    };
    vec![
        "ui-toast".to_string(),
        format!("ui-toast--{layout}"),
        format!("ui-toast--{variant}"),
    ]
}

pub fn toast_details_text(props: &ToastOptions, locale: Locale) -> String {
    let mut lines = vec![props.title.clone().unwrap_or_default()];
    if let Some(message) = props.message.as_deref().filter(|text| !text.is_empty()) {
        lines.push(message.to_string());
    }
    if !props.details.is_empty() {
        lines.push(String::new());
        lines.push(format!("{}:", t(locale, "warnings.diagnostics")));
        for detail in &props.details {
            let label = detail.get("label").and_then(Value::as_str).unwrap_or("");
            let value = match detail.get("value") {
                Some(Value::String(text)) => text.clone(),
                Some(Value::Number(number)) => number.to_string(),
                Some(Value::Bool(value)) => value.to_string(),
                _ => String::new(),
            };
            lines.push(format!("{label}: {value}"));
        }
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_ui::src::components::ui::toastTypes::ToastAction;
    use serde_json::json;

    fn details_options() -> ToastOptions {
        ToastOptions {
            layout: Some(ToastLayout::Bar),
            variant: Some(ToastVariant::Danger),
            title: Some("Failed".into()),
            message: Some("Could not save".into()),
            details: vec![json!({ "label": "Code", "value": 500 })],
            ..ToastOptions::default()
        }
    }

    #[core::prelude::v1::test]
    fn computes_default_durations_and_classes() {
        assert_eq!(toast_duration_ms(&ToastOptions::default()), 6000.0);
        assert_eq!(
            toast_duration_ms(&ToastOptions { variant: Some(ToastVariant::Danger), ..ToastOptions::default() }),
            12000.0
        );
        assert_eq!(
            toast_duration_ms(&ToastOptions { layout: Some(ToastLayout::Bar), variant: Some(ToastVariant::Danger), ..ToastOptions::default() }),
            8000.0
        );
        assert_eq!(
            toast_duration_ms(&ToastOptions { duration: Some(1234.0), ..ToastOptions::default() }),
            1234.0
        );
        assert_eq!(toast_classes(&details_options()), vec!["ui-toast", "ui-toast--bar", "ui-toast--danger"]);
    }

    #[core::prelude::v1::test]
    fn pauses_timer_while_details_are_open_and_resumes() {
        let props = ToastOptions::default();
        let mut state = ToastState::new(&props, 1000.0, false);
        assert!(!state.timer.is_paused());
        state.toggle_details(2000.0);
        assert!(state.details_open);
        assert!(state.timer.is_paused());
        assert_eq!(state.resume(2500.0), None);
        state.toggle_details(3000.0);
        assert!(!state.details_open);
        assert_eq!(state.timer.deadline(), Some(8000.0));
    }

    #[core::prelude::v1::test]
    fn copies_formatted_details_and_resets_copied_flag() {
        let props = details_options();
        let locale = Locale::En;
        let text = toast_details_text(&props, locale);
        assert!(text.starts_with("Failed\nCould not save\n\n"));
        assert!(text.contains("Code: 500"));
        let mut state = ToastState::new(&props, 0.0, false);
        let mut copied = None;
        assert!(state.copy_details(&props, locale, 100.0, |value| {
            copied = Some(value.to_string());
            true
        }));
        assert!(state.copied);
        assert_eq!(copied.as_deref(), Some(text.as_str()));
        assert_eq!(state.copied_timer_deadline, Some(1500.0));
        state.tick(1499.0);
        assert!(state.copied);
        state.tick(1500.0);
        assert!(!state.copied);
        assert_eq!(state.copied_timer_deadline, None);
        assert!(!state.copy_text("x", 2000.0, |_| false));
        assert!(!state.copied);
    }

    #[core::prelude::v1::test]
    fn dismiss_emits_and_unmount_clears_copy_timer() {
        let props = ToastOptions {
            title: Some("Saved".into()),
            actions: vec![ToastAction { label: "Undo".into() }],
            ..ToastOptions::default()
        };
        let mut state = ToastState::new(&props, 0.0, false);
        let mut closed = false;
        state.dismiss(|| closed = true);
        assert!(closed);
        state.copy_text("text", 0.0, |_| true);
        state.on_unmount();
        assert_eq!(state.copied_timer_deadline, None);
        assert!(!state.should_close(5999.0));
        assert!(state.should_close(6000.0));
    }
}
