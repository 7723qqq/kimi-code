//! Port of packages/product/src/ui-preferences/common/ops.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/product/src/ui-preferences/common/ops.ts";

#[derive(Clone, Debug)]
pub enum UiPreferenceOperation {
    Set { key: String, value: Value },
    Unset { key: String },
    Add { key: String, value: Value },
    Remove { key: String, value: Value },
    SetField { key: String, field: String, value: Value },
    UnsetField { key: String, field: String },
}

#[derive(Clone, Debug, PartialEq)]
pub enum UiPreferenceOpResult {
    Ok(Option<Value>),
    Err { expected: &'static str },
}

pub fn is_plain_preference_object(value: &Value) -> bool {
    value.is_object()
}

pub fn same_ui_preference_value(a: &Value, b: &Value) -> bool {
    // JSON.stringify equality: serde_json preserve_order preserves key order,
    // so serialized strings match when construction order matches.
    serde_json::to_string(a).ok() == serde_json::to_string(b).ok()
}

pub fn apply_ui_preference_op(current: Option<&Value>, op: &UiPreferenceOperation) -> UiPreferenceOpResult {
    use UiPreferenceOperation::*;
    match op {
        Set { value, .. } => UiPreferenceOpResult::Ok(Some(value.clone())),
        Unset { .. } => UiPreferenceOpResult::Ok(None),
        Add { value, .. } | Remove { value, .. } => {
            let is_add = matches!(op, Add { .. });
            let current = match current {
                None => {
                    return if is_add {
                        UiPreferenceOpResult::Ok(Some(json!([value])))
                    } else {
                        UiPreferenceOpResult::Ok(None)
                    }
                }
                Some(v) if !v.is_array() => {
                    return UiPreferenceOpResult::Err { expected: "array" }
                }
                Some(v) => v,
            };
            let items = current.as_array().cloned().unwrap_or_default();
            let present = items.iter().any(|item| same_ui_preference_value(item, value));
            if is_add {
                if present {
                    UiPreferenceOpResult::Ok(Some(Value::Array(items)))
                } else {
                    let mut items = items;
                    items.push(value.clone());
                    UiPreferenceOpResult::Ok(Some(Value::Array(items)))
                }
            } else {
                let remaining: Vec<Value> = items
                    .into_iter()
                    .filter(|item| !same_ui_preference_value(item, value))
                    .collect();
                UiPreferenceOpResult::Ok(Some(Value::Array(remaining)))
            }
        }
        SetField { field, value, .. } => {
            let current_obj = match current {
                None => None,
                Some(v) if !is_plain_preference_object(v) => {
                    return UiPreferenceOpResult::Err { expected: "object" }
                }
                Some(v) => v.as_object(),
            };
            let mut obj = current_obj.cloned().unwrap_or_default();
            obj.insert(field.clone(), value.clone());
            UiPreferenceOpResult::Ok(Some(Value::Object(obj)))
        }
        UnsetField { field, .. } => {
            let current_obj = match current {
                None => return UiPreferenceOpResult::Ok(None),
                Some(v) if !is_plain_preference_object(v) => {
                    return UiPreferenceOpResult::Err { expected: "object" }
                }
                Some(v) => v.as_object(),
            };
            let mut obj = current_obj.cloned().unwrap_or_default();
            obj.shift_remove(field);
            UiPreferenceOpResult::Ok(Some(Value::Object(obj)))
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::prelude::json;
    use super::{TS_SOURCE, UiPreferenceOperation, UiPreferenceOpResult, is_plain_preference_object, same_ui_preference_value, apply_ui_preference_op};

    #[core::prelude::v1::test]
    fn set_unset_and_array_ops() {
        let key = "k".to_string();
        assert_eq!(
            apply_ui_preference_op(None, &UiPreferenceOperation::Set { key: key.clone(), value: json!(1) }),
            UiPreferenceOpResult::Ok(Some(json!(1)))
        );
        assert_eq!(
            apply_ui_preference_op(Some(&json!(1)), &UiPreferenceOperation::Unset { key: key.clone() }),
            UiPreferenceOpResult::Ok(None)
        );
        let add = UiPreferenceOperation::Add { key: key.clone(), value: json!("a") };
        assert_eq!(apply_ui_preference_op(None, &add), UiPreferenceOpResult::Ok(Some(json!(["a"]))));
        assert_eq!(
            apply_ui_preference_op(Some(&json!(["a"])), &add),
            UiPreferenceOpResult::Ok(Some(json!(["a"])))
        );
        let remove = UiPreferenceOperation::Remove { key: key.clone(), value: json!("a") };
        assert_eq!(
            apply_ui_preference_op(Some(&json!(["a", "b"])), &remove),
            UiPreferenceOpResult::Ok(Some(json!(["b"])))
        );
        assert_eq!(
            apply_ui_preference_op(Some(&json!({"x": 1})), &add),
            UiPreferenceOpResult::Err { expected: "array" }
        );
    }

    #[core::prelude::v1::test]
    fn field_ops() {
        let key = "k".to_string();
        let set = UiPreferenceOperation::SetField { key: key.clone(), field: "a".into(), value: json!(1) };
        assert_eq!(
            apply_ui_preference_op(Some(&json!({"b": 2})), &set),
            UiPreferenceOpResult::Ok(Some(json!({"b": 2, "a": 1})))
        );
        let unset = UiPreferenceOperation::UnsetField { key: key.clone(), field: "a".into() };
        assert_eq!(
            apply_ui_preference_op(Some(&json!({"a": 1, "b": 2})), &unset),
            UiPreferenceOpResult::Ok(Some(json!({"b": 2})))
        );
        assert_eq!(apply_ui_preference_op(None, &unset), UiPreferenceOpResult::Ok(None));
        assert_eq!(
            apply_ui_preference_op(Some(&json!([1])), &set),
            UiPreferenceOpResult::Err { expected: "object" }
        );
    }
}