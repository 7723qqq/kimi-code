//! Port of `packages/app-ui/src/components/ui/AuthStateIcon.vue` (20 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/AuthStateIcon.vue";
pub const TS_LINES: usize = 20;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthStateKind {
    Success,
    Expired,
    Error,
}

impl AuthStateKind {
    pub fn from_str(value: &str) -> Option<Self> {
        match value {
            "success" => Some(Self::Success),
            "expired" => Some(Self::Expired),
            "error" => Some(Self::Error),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AuthStateIconSpec {
    pub kind: String,
    pub width: f64,
    pub height: f64,
    pub view_box: String,
    pub stroke: String,
    pub stroke_width: f64,
    pub aria_hidden: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub kind: String,
}

impl Props {
    pub fn resolved_kind(&self) -> AuthStateKind {
        AuthStateKind::from_str(&self.kind).unwrap_or(AuthStateKind::Error)
    }

    pub fn spec(&self) -> AuthStateIconSpec {
        let kind = self.resolved_kind();
        let (size, stroke, width) = match kind {
            AuthStateKind::Success => (36.0, "var(--color-success)", 2.0),
            AuthStateKind::Expired => (28.0, "var(--color-danger)", 1.5),
            AuthStateKind::Error => (28.0, "var(--color-warning)", 1.5),
        };
        AuthStateIconSpec {
            kind: match kind {
                AuthStateKind::Success => "success",
                AuthStateKind::Expired => "expired",
                AuthStateKind::Error => "error",
            }
            .to_string(),
            width: size,
            height: size,
            view_box: format!("0 0 {size} {size}"),
            stroke: stroke.to_string(),
            stroke_width: width,
            aria_hidden: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn builds_icon_specs_for_each_kind() {
        let success = Props { kind: "success".into() }.spec();
        assert_eq!(success.width, 36.0);
        assert_eq!(success.view_box, "0 0 36 36");
        assert_eq!(success.stroke, "var(--color-success)");
        let expired = Props { kind: "expired".into() }.spec();
        assert_eq!(expired.width, 28.0);
        assert_eq!(expired.stroke, "var(--color-danger)");
        let error = Props { kind: "error".into() }.spec();
        assert_eq!(error.stroke, "var(--color-warning)");
        assert!(error.aria_hidden);
    }

    #[core::prelude::v1::test]
    fn unknown_kind_falls_back_to_error() {
        let props = Props { kind: "unexpected".into() };
        assert_eq!(props.resolved_kind(), AuthStateKind::Error);
        assert_eq!(props.spec().kind, "error");
    }
}
