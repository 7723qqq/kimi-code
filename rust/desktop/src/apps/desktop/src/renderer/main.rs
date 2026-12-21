//! Port of `apps/desktop/src/renderer/main.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/main.ts";
pub const TS_LINES: usize = 134;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const TS_EXPORTS: &[(&str, &str)] = &[
];


/// TS `setTheme` report: only light/dark are forwarded, everything else is
/// reported as system.
pub fn normalized_theme_choice(color_scheme: &str) -> &'static str {
    match color_scheme {
        "light" => "light",
        "dark" => "dark",
        _ => "system",
    }
}

/// The document element classes the renderer bootstrap adds, in TS order.
pub fn document_classes(is_macos_desktop: bool, is_windows_desktop: bool, has_custom_title_bar: bool) -> Vec<&'static str> {
    let mut classes = Vec::new();
    if is_macos_desktop {
        classes.push("macos-desktop");
    }
    if is_windows_desktop {
        classes.push("windows-desktop");
    }
    if has_custom_title_bar {
        classes.push("custom-titlebar");
    }
    classes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn normalizes_theme_and_lists_document_classes() {
        assert_eq!(normalized_theme_choice("light"), "light");
        assert_eq!(normalized_theme_choice("dark"), "dark");
        assert_eq!(normalized_theme_choice("system"), "system");
        assert_eq!(normalized_theme_choice(""), "system");
        assert_eq!(document_classes(true, false, true), vec!["macos-desktop", "custom-titlebar"]);
        assert_eq!(document_classes(false, true, false), vec!["windows-desktop"]);
        assert!(document_classes(false, false, false).is_empty());
    }
}
