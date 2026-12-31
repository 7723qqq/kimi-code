//! Port of `packages/app-components/src/chat/StatusGlyph.vue` (43 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/StatusGlyph.vue";
pub const TS_LINES: usize = 43;

pub const TS_FUNCTIONS: &[&str] = &["glyphIcon"];

pub const TS_EXPORTS: &[(&str, &str)] = &[("StatusGlyphStatus", "type")];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusGlyphStatus {
    Pending,
    Run,
    Done,
    Fail,
}

impl StatusGlyphStatus {
    pub fn class_name(self) -> &'static str {
        match self {
            Self::Pending => "s-pending",
            Self::Run => "s-run",
            Self::Done => "s-done",
            Self::Fail => "s-fail",
        }
    }

    pub fn is_spinner(self) -> bool {
        self == Self::Run
    }

    pub fn icon_name(self) -> Option<&'static str> {
        match self {
            Self::Run => None,
            Self::Pending => Some("circle-empty"),
            Self::Done => Some("circle-check-filled"),
            Self::Fail => Some("close"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Props {
    pub status: StatusGlyphStatus,
}

pub fn status_glyph_el(status: StatusGlyphStatus, th: Theme) -> Div {
    let (glyph, color) = match status {
        StatusGlyphStatus::Pending => ("○", th.faint),
        StatusGlyphStatus::Run => ("◎", th.accent),
        StatusGlyphStatus::Done => ("✓", th.success),
        StatusGlyphStatus::Fail => ("✕", th.danger),
    };
    div().flex_none().text_size(px(12.)).text_color(color).child(glyph)
}

pub fn glyph_icon(status: StatusGlyphStatus) -> &'static str {
    match status {
        StatusGlyphStatus::Pending => "circle",
        StatusGlyphStatus::Run => "loader",
        StatusGlyphStatus::Done => "check",
        StatusGlyphStatus::Fail => "x",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn maps_status_to_glyph_or_spinner() {
        assert!(StatusGlyphStatus::Run.is_spinner());
        assert_eq!(StatusGlyphStatus::Run.icon_name(), None);
        assert_eq!(StatusGlyphStatus::Pending.icon_name(), Some("circle-empty"));
        assert_eq!(StatusGlyphStatus::Done.icon_name(), Some("circle-check-filled"));
        assert_eq!(StatusGlyphStatus::Fail.icon_name(), Some("close"));
    }
}
