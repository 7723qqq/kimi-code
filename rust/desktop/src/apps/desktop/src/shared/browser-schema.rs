//! Port of apps/desktop/src/shared/browser-schema.ts.

use serde_json::Value;

pub const BROWSER_ID_MIN_LENGTH: usize = 1;
pub const BROWSER_ID_MAX_LENGTH: usize = 128;
pub const BROWSER_REQUEST_ID_MIN: i64 = 1;
pub const BROWSER_REQUEST_ID_MAX: i64 = 9_007_199_254_740_991;

pub fn is_browser_schema_id(value: &Value) -> bool {
    let Some(text) = value.as_str() else {
        return false;
    };
    let units = text.encode_utf16().count();
    if !(BROWSER_ID_MIN_LENGTH..=BROWSER_ID_MAX_LENGTH).contains(&units) {
        return false;
    }
    text.chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, ':' | '_' | '-'))
}

pub fn is_browser_nonnegative_number(value: &Value) -> bool {
    value
        .as_f64()
        .map(|number| number.is_finite() && number >= 0.0)
        .unwrap_or(false)
}

pub fn is_browser_request_id(value: &Value) -> bool {
    let Some(number) = value.as_i64() else {
        return false;
    };
    (BROWSER_REQUEST_ID_MIN..=BROWSER_REQUEST_ID_MAX).contains(&number)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn validates_browser_schema_primitives() {
        assert!(is_browser_schema_id(&json!("tab:1_a-b")));
        assert!(!is_browser_schema_id(&json!("")));
        assert!(!is_browser_schema_id(&json!("bad id")));
        assert!(is_browser_nonnegative_number(&json!(0)));
        assert!(!is_browser_nonnegative_number(&json!(-1)));
        assert!(!is_browser_nonnegative_number(&json!("1")));
        assert!(is_browser_request_id(&json!(1)));
        assert!(!is_browser_request_id(&json!(0)));
        assert!(!is_browser_request_id(&json!(1.5)));
    }
}