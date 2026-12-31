//! Port of `packages/app-components/src/chat/historyState.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/chat/historyState.ts";
pub const TS_LINES: usize = 9;

pub const TS_FUNCTIONS: &[&str] = &["useHistoryState"];

pub trait HistoryStateStore {
    fn has(&self, key: &str) -> bool;
    fn get(&self, key: &str) -> Value;
    fn set(&mut self, key: &str, next: &Value);
}

#[derive(Clone, Debug, Default)]
pub struct MemoryHistoryStateStore {
    pub values: std::collections::BTreeMap<String, Value>,
}

impl HistoryStateStore for MemoryHistoryStateStore {
    fn has(&self, key: &str) -> bool { self.values.contains_key(key) }
    fn get(&self, key: &str) -> Value { self.values.get(key).cloned().unwrap_or(Value::Null) }
    fn set(&mut self, key: &str, next: &Value) { self.values.insert(key.to_string(), next.clone()); }
}

pub struct HistoryStateSlot {
    key: String,
    value: Value,
}

impl HistoryStateSlot {
    pub fn new(key: impl Into<String>, initial: Value, state: &dyn HistoryStateStore) -> Self {
        let key = key.into();
        let value = if state.has(&key) {
            state.get(&key)
        } else {
            initial
        };
        Self { key, value }
    }

    pub fn value(&self) -> &Value {
        &self.value
    }

    pub fn set(&mut self, next: Value, state: &mut dyn HistoryStateStore) {
        self.value = next;
        state.set(&self.key, &self.value);
    }
}

#[cfg(test)]
mod tests {
    use super::{HistoryStateSlot, HistoryStateStore};
    use crate::prelude::Value;

    #[derive(Default)]
    struct Store {
        value: Option<Value>,
    }
    impl HistoryStateStore for Store {
        fn has(&self, _key: &str) -> bool {
            self.value.is_some()
        }
        fn get(&self, _key: &str) -> Value {
            self.value.clone().unwrap_or(Value::Null)
        }
        fn set(&mut self, _key: &str, next: &Value) {
            self.value = Some(next.clone());
        }
    }

    #[test]
    fn reads_existing_and_persists_updates() {
        let mut store = Store { value: Some(Value::from(7)) };
        let mut slot = HistoryStateSlot::new("k", Value::from(1), &store);
        assert_eq!(slot.value(), &Value::from(7));
        slot.set(Value::from(9), &mut store);
        assert_eq!(store.value, Some(Value::from(9)));
    }
}