//! Port of packages/app-core/src/lib/safeStorage.ts (storage abstraction).

use serde_json::Value;

pub trait StringStorage {
    fn get_item(&self, key: &str) -> Result<Option<String>, ()>;
    fn set_item(&mut self, key: &str, value: &str) -> Result<(), ()>;
    fn remove_item(&mut self, key: &str) -> Result<(), ()>;
}

pub fn safe_get_string(storage: &dyn StringStorage, key: &str) -> Option<String> {
    storage.get_item(key).ok().flatten()
}

pub fn safe_set_string(storage: &mut dyn StringStorage, key: &str, value: &str) {
    let _ = storage.set_item(key, value);
}

pub fn safe_remove(storage: &mut dyn StringStorage, key: &str) {
    let _ = storage.remove_item(key);
}

pub fn safe_set_json(storage: &mut dyn StringStorage, key: &str, value: &Value) {
    if let Ok(serialized) = serde_json::to_string(value) {
        let _ = storage.set_item(key, &serialized);
    }
}

pub fn safe_get_json(storage: &dyn StringStorage, key: &str) -> Option<Value> {
    let raw = safe_get_string(storage, key)?;
    serde_json::from_str(&raw).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashMap;

    #[derive(Default)]
    struct MemoryStorage {
        data: HashMap<String, String>,
        fail: bool,
    }

    impl StringStorage for MemoryStorage {
        fn get_item(&self, key: &str) -> Result<Option<String>, ()> {
            if self.fail {
                Err(())
            } else {
                Ok(self.data.get(key).cloned())
            }
        }
        fn set_item(&mut self, key: &str, value: &str) -> Result<(), ()> {
            if self.fail {
                Err(())
            } else {
                self.data.insert(key.to_string(), value.to_string());
                Ok(())
            }
        }
        fn remove_item(&mut self, key: &str) -> Result<(), ()> {
            if self.fail {
                Err(())
            } else {
                self.data.remove(key);
                Ok(())
            }
        }
    }

    #[core::prelude::v1::test]
    fn reads_writes_and_swallows_errors() {
        let mut storage = MemoryStorage::default();
        assert_eq!(safe_get_string(&storage, "missing"), None);
        safe_set_string(&mut storage, "k", "v");
        assert_eq!(safe_get_string(&storage, "k").as_deref(), Some("v"));
        safe_set_json(&mut storage, "j", &json!({"a": [1, 2]}));
        assert_eq!(safe_get_json(&storage, "j"), Some(json!({"a": [1, 2]})));
        safe_remove(&mut storage, "k");
        assert_eq!(safe_get_string(&storage, "k"), None);
        let mut failing = MemoryStorage { fail: true, ..Default::default() };
        assert_eq!(safe_get_string(&failing, "x"), None);
        safe_set_string(&mut failing, "x", "y");
        safe_set_json(&mut failing, "x", &json!(1));
        safe_remove(&mut failing, "x");
        assert!(failing.data.is_empty());
    }
}