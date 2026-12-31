//! Port of apps/desktop/src/shared/browser-validator.ts.

use serde_json::Value;

#[derive(Clone, Copy)]
pub struct BrowserValidator<T> {
    check: fn(&Value) -> bool,
    parse: fn(&Value) -> Option<T>,
}

pub fn define_browser_validator<T>(
    check: fn(&Value) -> bool,
    parse: fn(&Value) -> Option<T>,
) -> BrowserValidator<T> {
    BrowserValidator::define(check, parse)
}

pub fn browser_validator_schema(value: &Value, keys: &[&str]) -> Option<Value> {
    pick_object_keys(value, keys)
}

impl<T> BrowserValidator<T> {
    pub fn define(check: fn(&Value) -> bool, parse: fn(&Value) -> Option<T>) -> Self {
        Self { check, parse }
    }

    pub fn is_valid(&self, value: &Value) -> bool {
        (self.check)(value)
    }

    pub fn parse(&self, value: &Value) -> Option<T> {
        (self.parse)(value)
    }
}

pub fn pick_object_keys(value: &Value, keys: &[&str]) -> Option<Value> {
    let object = value.as_object()?;
    let mut picked = serde_json::Map::new();
    for key in keys {
        if let Some(item) = object.get(*key) {
            picked.insert((*key).to_string(), item.clone());
        }
    }
    Some(Value::Object(picked))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn strict_string(value: &Value) -> bool {
        value.is_string()
    }

    fn parse_string(value: &Value) -> Option<String> {
        strict_string(value).then(|| value.as_str().unwrap().to_string())
    }

    #[core::prelude::v1::test]
    fn validator_checks_and_parses() {
        let validator = BrowserValidator::define(strict_string, parse_string);
        assert!(validator.is_valid(&json!("ok")));
        assert_eq!(validator.parse(&json!("ok")), Some("ok".to_string()));
        assert!(!validator.is_valid(&json!(1)));
        assert_eq!(validator.parse(&json!(1)), None);
    }

    #[core::prelude::v1::test]
    fn picks_only_present_known_keys() {
        let picked = pick_object_keys(&json!({"a": 1, "b": 2, "c": 3}), &["a", "c", "missing"]).unwrap();
        assert_eq!(picked, json!({"a": 1, "c": 3}));
        assert!(pick_object_keys(&json!([]), &["a"]).is_none());
    }
}