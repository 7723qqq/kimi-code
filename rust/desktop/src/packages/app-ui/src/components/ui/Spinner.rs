//! Port of `packages/app-ui/src/components/ui/Spinner.vue` (85 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::packages::app_i18n::src::i18n::{t, Locale};

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/Spinner.vue";
pub const TS_LINES: usize = 85;

pub const TS_FUNCTIONS: &[&str] = &["syncMotion"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const SPIN_DURATION_MS: f64 = 850.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Props {
    pub size: String,
    pub label: String,
}

impl Default for Props {
    fn default() -> Self {
        Self { size: "md".to_string(), label: String::new() }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SpinnerMotion {
    pub mounted: bool,
    pub has_element: bool,
    pub reduce_motion: bool,
    pub spin_active: bool,
    pub spin_start_time: Option<f64>,
}

impl SpinnerMotion {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn mount(&mut self, has_element: bool) {
        self.mounted = true;
        self.has_element = has_element && has_element;
        if self.has_element {
            self.reduce_motion = false;
            self.sync_motion();
        }
    }

    pub fn set_reduce_motion(&mut self, reduce_motion: bool) {
        self.reduce_motion = reduce_motion;
        self.sync_motion();
    }

    pub fn sync_motion(&mut self) {
        if !self.has_element {
            return;
        }
        if self.reduce_motion {
            self.spin_active = false;
            self.spin_start_time = None;
            return;
        }
        if self.spin_active {
            return;
        }
        self.spin_active = true;
        self.spin_start_time = Some(0.0);
    }

    pub fn unmount(&mut self) {
        self.mounted = false;
        self.reduce_motion = false;
        self.spin_active = false;
        self.spin_start_time = None;
    }
}

impl Props {
    pub fn classes(&self) -> String {
        format!("ui-spinner ui-spinner--{}", self.size)
    }

    pub fn aria_label(&self, locale: Locale) -> String {
        if self.label.is_empty() {
            t(locale, "common.loading").to_string()
        } else {
            self.label.clone()
        }
    }

    #[track_caller]
    pub fn spinner_el(&self, locale: Locale) -> AnyElement {
        let size = match self.size.as_str() { "xs" => 16., "sm" => 14., "lg" => 28., _ => 18. };
        let th = theme();
        let radius = if self.size == "xs" { 10.875 } else { 9. };
        let data = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="{radius}" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-dasharray="56 56" stroke-dashoffset="38"/></svg>"#);
        div().id(ElementId::CodeLocation(*std::panic::Location::caller())).role(Role::Status).aria_label(self.aria_label(locale)).relative().size(px(size)).flex_none()
            .child(svg().data(br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="9" fill="none" stroke="currentColor" stroke-width="2.2"/></svg>"#)
                .absolute().inset_0().size_full().text_color(th.line))
            .child(svg().data(data.as_bytes()).size_full().text_color(th.accent)
                .with_timed_transformation(TimedTransformation::rotation(Duration::from_millis(850), Transformation::default())))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn classes_and_aria_label_default_to_loading_copy() {
        let props = Props::default();
        assert_eq!(props.classes(), "ui-spinner ui-spinner--md");
        assert_eq!(props.aria_label(Locale::En), t(Locale::En, "common.loading"));
        let labeled = Props { size: "lg".into(), label: "Loading report".into() };
        assert_eq!(labeled.classes(), "ui-spinner ui-spinner--lg");
        assert_eq!(labeled.aria_label(Locale::Zh), "Loading report");
    }

    #[core::prelude::v1::test]
    fn motion_starts_once_and_cancels_for_reduced_motion() {
        let mut motion = SpinnerMotion::new();
        motion.mount(true);
        assert!(motion.spin_active);
        assert_eq!(motion.spin_start_time, Some(0.0));
        motion.sync_motion();
        assert!(motion.spin_active);
        motion.set_reduce_motion(true);
        assert!(!motion.spin_active);
        assert_eq!(motion.spin_start_time, None);
        motion.set_reduce_motion(false);
        assert!(motion.spin_active);
        motion.unmount();
        assert!(!motion.mounted && !motion.spin_active);
        let mut missing = SpinnerMotion::new();
        missing.mount(false);
        assert!(!missing.spin_active);
        missing.sync_motion();
        assert!(!missing.spin_active);
    }
}
