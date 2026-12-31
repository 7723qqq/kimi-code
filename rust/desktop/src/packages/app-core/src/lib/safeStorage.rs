//! Port of packages/app-core/src/lib/safeStorage.ts (storage abstraction).

use serde_json::Value;

pub trait StringStorage {
    fn get_item(&self, key: &str) -> Result<Option<String>, ()>;
    fn set_item(&mut self, key: &str, value: &str) -> Result<(), ()>;
    fn remove_item(&mut self, key: &str) -> Result<(), ()>;
}

#[derive(Clone)]
pub struct DesktopStringStorage {
    path: std::path::PathBuf,
    errors: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

fn desktop_storage_lock() -> &'static std::sync::Mutex<()> {
    static LOCK: std::sync::OnceLock<std::sync::Mutex<()>> = std::sync::OnceLock::new();
    LOCK.get_or_init(|| std::sync::Mutex::new(()))
}

impl DesktopStringStorage {
    pub fn at(path: std::path::PathBuf) -> Self { Self { path, errors: Default::default() } }

    pub fn shared() -> Self {
        static STORAGE: std::sync::OnceLock<DesktopStringStorage> = std::sync::OnceLock::new();
        STORAGE.get_or_init(|| Self::at(crate::apps::desktop::src::main::home::kimi_home().join("client-storage.json"))).clone()
    }

    fn read_all(&self) -> Result<serde_json::Map<String, Value>, String> {
        let text = match std::fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Default::default()),
            Err(error) => return Err(format!("read client storage {}: {error}", self.path.display())),
        };
        let value: Value = serde_json::from_str(&text).map_err(|error| format!("parse client storage {}: {error}", self.path.display()))?;
        let map = value.as_object().ok_or_else(|| format!("client storage {} must contain an object", self.path.display()))?;
        if map.values().any(|value| !value.is_string()) { return Err(format!("client storage {} contains a non-string value", self.path.display())); }
        Ok(map.clone())
    }

    pub fn record_error(&self, error: String) {
        let mut errors = self.errors.lock().unwrap_or_else(|error| error.into_inner());
        if errors.last() != Some(&error) { errors.push(error); }
    }

    pub fn take_errors(&self) -> Vec<String> { std::mem::take(&mut *self.errors.lock().unwrap_or_else(|error| error.into_inner())) }

    pub fn entries(&self) -> Result<Vec<(String, String)>, String> {
        let _guard = desktop_storage_lock().lock().unwrap_or_else(|error| error.into_inner());
        Ok(self.read_all()?.into_iter().map(|(key, value)| (key, value.as_str().unwrap().to_string())).collect())
    }

    pub fn get_string(&self, key: &str) -> Result<Option<String>, String> {
        let _guard = desktop_storage_lock().lock().unwrap_or_else(|error| error.into_inner());
        Ok(self.read_all()?.get(key).and_then(Value::as_str).map(str::to_string))
    }

    pub fn set_string(&self, key: &str, value: Option<&str>) -> Result<(), String> {
        let _guard = desktop_storage_lock().lock().unwrap_or_else(|error| error.into_inner());
        let mut map = self.read_all()?;
        match value {
            Some(value) => { if map.get(key).and_then(Value::as_str) == Some(value) { return Ok(()); } map.insert(key.to_string(), Value::String(value.to_string())); }
            None => { if map.remove(key).is_none() { return Ok(()); } }
        }
        crate::apps::desktop::src::main::app::atomic_json::write_json_atomic(&self.path, &Value::Object(map))
    }
}

impl StringStorage for DesktopStringStorage {
    fn get_item(&self, key: &str) -> Result<Option<String>, ()> { self.get_string(key).map_err(|error| self.record_error(error)) }
    fn set_item(&mut self, key: &str, value: &str) -> Result<(), ()> { self.set_string(key, Some(value)).map_err(|error| self.record_error(error)) }
    fn remove_item(&mut self, key: &str) -> Result<(), ()> { self.set_string(key, None).map_err(|error| self.record_error(error)) }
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