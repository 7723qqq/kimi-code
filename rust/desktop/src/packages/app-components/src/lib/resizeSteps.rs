//! Port of `packages/app-components/src/lib/resizeSteps.ts`.
#![allow(dead_code, unused_imports)]
use crate::prelude::*;
pub const TS_SOURCE: &str = "packages/app-components/src/lib/resizeSteps.ts";
pub const TS_LINES: usize = 11;
pub const TS_FUNCTIONS: &[&str] = &["resizeHandleStep"];
fn read_step(raw: Option<&str>, fallback: f64) -> f64 {
    raw.and_then(|v| v.trim().trim_end_matches("px").trim().parse::<f64>().ok())
        .filter(|v| *v != 0.0 && !v.is_nan())
        .unwrap_or(fallback)
}
pub fn resize_handle_step(shift: bool, css_large: Option<&str>, css_regular: Option<&str>) -> f64 {
    if shift { read_step(css_large, 48.0) } else { read_step(css_regular, 16.0) }
}
#[cfg(test)]
mod tests {
    use super::resize_handle_step;
    #[test]
    fn css_or_default_step() {
        assert_eq!(resize_handle_step(false, None, Some("20px")), 20.0);
        assert_eq!(resize_handle_step(true, None, None), 48.0);
    }
}