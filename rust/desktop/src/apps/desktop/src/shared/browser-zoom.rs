pub const BROWSER_ZOOM_STEPS: [f64; 17] = [
    0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0, 4.0, 5.0,
];

pub fn is_browser_zoom_factor(value: &serde_json::Value) -> bool {
    let Some(number) = value.as_f64() else { return false };
    number.is_finite() && number >= BROWSER_ZOOM_STEPS[0] && number <= BROWSER_ZOOM_STEPS[16]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn checks_zoom_bounds() {
        assert_eq!(BROWSER_ZOOM_STEPS.len(), 17);
        assert!(is_browser_zoom_factor(&serde_json::json!(1.0)));
        assert!(is_browser_zoom_factor(&serde_json::json!(0.25)));
        assert!(is_browser_zoom_factor(&serde_json::json!(5.0)));
        assert!(!is_browser_zoom_factor(&serde_json::json!(0.2)));
        assert!(!is_browser_zoom_factor(&serde_json::json!("1")));
    }
}