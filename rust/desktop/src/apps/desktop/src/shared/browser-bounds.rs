//! Port of apps/desktop/src/shared/browser-bounds.ts.

use serde_json::Value;

use super::browser_schema::is_browser_nonnegative_number;

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserBounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

pub fn parse_browser_bounds(value: &Value) -> Option<BrowserBounds> {
    let object = value.as_object()?;
    let read = |key: &str| -> Option<f64> {
        let item = object.get(key)?;
        if !is_browser_nonnegative_number(item) {
            return None;
        }
        item.as_f64()
    };
    let x = read("x")?;
    let y = read("y")?;
    let width = read("width")?;
    let height = read("height")?;
    Some(BrowserBounds {
        x: x.round(),
        y: y.round(),
        width: width.round(),
        height: height.round(),
    })
}

pub fn as_browser_bounds(value: &Value) -> Option<BrowserBounds> {
    parse_browser_bounds(value)
}

/// The inverse of `parse_browser_bounds`: the four fields as a JSON object.
pub fn browser_bounds_to_json(bounds: &BrowserBounds) -> Value {
    serde_json::json!({
        "x": bounds.x,
        "y": bounds.y,
        "width": bounds.width,
        "height": bounds.height,
    })
}

#[cfg(test)]
mod tests {
    use super::as_browser_bounds;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn rounds_nonnegative_bounds_and_rejects_bad_values() {
        assert_eq!(
            as_browser_bounds(&json!({"x": 1.4, "y": 2.6, "width": 100.2, "height": 50.5})),
            Some(super::BrowserBounds { x: 1.0, y: 3.0, width: 100.0, height: 51.0 })
        );
        assert!(as_browser_bounds(&json!({"x": -1, "y": 0, "width": 1, "height": 1})).is_none());
        assert!(as_browser_bounds(&json!({"x": 1, "y": 0, "width": 1})).is_none());
        assert!(as_browser_bounds(&json!(null)).is_none());
    }
}