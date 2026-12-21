//! Port of `apps/desktop/src/renderer/lib/browserOverlaySize.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/browserOverlaySize.ts";
pub const TS_LINES: usize = 7;

pub const TS_FUNCTIONS: &[&str] = &["measureBrowserOverlayCard"];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OverlayCardSize {
    pub width: f64,
    pub height: f64,
}

fn parsed_or(raw: Option<&str>, fallback: f64) -> f64 {
    raw.and_then(|s| {
        let t = s.trim();
        let end = t
            .char_indices()
            .find(|(i, c)| {
                !(c.is_ascii_digit() || *c == '.' || *c == '-' || *c == '+' || *c == 'e' || *c == 'E')
                    || (*c == '-' || *c == '+') && *i > 0
            })
            .map(|(i, _)| i)
            .unwrap_or(t.len());
        t[..end].parse::<f64>().ok()
    })
        .filter(|n| !n.is_nan() && *n != 0.0)
        .unwrap_or(fallback)
}

pub fn measure_browser_overlay_card(
    computed_width: Option<&str>,
    offset_width: f64,
    computed_height: Option<&str>,
    offset_height: f64,
) -> OverlayCardSize {
    OverlayCardSize {
        width: parsed_or(computed_width, offset_width).ceil(),
        height: parsed_or(computed_height, offset_height).ceil(),
    }
}

#[cfg(test)]
mod tests {
    use super::{measure_browser_overlay_card, OverlayCardSize};

    #[test]
    fn uses_computed_style_and_rounds_up() {
        assert_eq!(
            measure_browser_overlay_card(Some("120.2px"), 10.0, Some("48"), 20.0),
            OverlayCardSize { width: 121.0, height: 48.0 }
        );
    }

    #[test]
    fn falls_back_to_offset_size() {
        assert_eq!(
            measure_browser_overlay_card(Some("auto"), 33.0, None, 44.0),
            OverlayCardSize { width: 33.0, height: 44.0 }
        );
    }
}