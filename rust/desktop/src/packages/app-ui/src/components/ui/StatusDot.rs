//! Port of `packages/app-ui/src/components/ui/StatusDot.vue` (89 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/StatusDot.vue";
pub const TS_LINES: usize = 89;

pub const TS_FUNCTIONS: &[&str] = &["normalize"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("DotKind", "type"),
];

pub type DotKind = String;
pub const DOT_KIND_VALUES: &[&str] = &["ok", "error", "running", "suspended", "unread", "archived", "idle"];

#[derive(Clone, Debug, PartialEq)]
pub struct Props {
    pub status: String,
    pub size: String,
    pub ring: String,
}

impl Default for Props {
    fn default() -> Self {
        Self { status: String::new(), size: "md".to_string(), ring: "none".to_string() }
    }
}

pub fn normalize_status_dot(status: &str) -> &'static str {
    match status {
        "ok" | "done" | "completed" | "success" => "ok",
        "error" | "failed" | "fail" | "danger" => "error",
        "running" | "run" | "working" | "in_progress" | "active" => "running",
        "suspended" => "suspended",
        "unread" => "unread",
        "archived" => "archived",
        _ => "idle",
    }
}

impl Props {
    pub fn kind(&self) -> &'static str {
        normalize_status_dot(&self.status)
    }

    pub fn classes(&self) -> Vec<String> {
        let mut classes = vec!["kw-dot".to_string(), format!("kw-dot--{}", self.kind()), format!("kw-dot--{}", self.size)];
        if self.ring != "none" && !self.ring.is_empty() {
            classes.push(format!("kw-dot--ring-{}", self.ring));
        }
        classes
    }

    pub fn class_attr(&self) -> String {
        self.classes().join(" ")
    }

    pub fn status_dot_el(&self) -> AnyElement {
        div()
            .id("kw-dot")
            .flex()
            .items_center()
            .child(self.kind().to_string())
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn normalizes_status_aliases() {
        assert_eq!(normalize_status_dot("done"), "ok");
        assert_eq!(normalize_status_dot("success"), "ok");
        assert_eq!(normalize_status_dot("failed"), "error");
        assert_eq!(normalize_status_dot("in_progress"), "running");
        assert_eq!(normalize_status_dot("active"), "running");
        assert_eq!(normalize_status_dot("archived"), "archived");
        assert_eq!(normalize_status_dot("mystery"), "idle");
        assert_eq!(normalize_status_dot(""), "idle");
    }

    #[core::prelude::v1::test]
    fn composes_classes_with_ring() {
        let props = Props { status: "working".into(), size: "lg".into(), ring: "halo".into() };
        assert_eq!(props.kind(), "running");
        assert_eq!(props.class_attr(), "kw-dot kw-dot--running kw-dot--lg kw-dot--ring-halo");
        let plain = Props::default();
        assert_eq!(plain.class_attr(), "kw-dot kw-dot--idle kw-dot--md");
    }
}
