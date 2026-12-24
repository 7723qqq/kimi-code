//! Port of `apps/desktop/src/renderer/lib/browserAnnotationAssets.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use std::collections::BTreeSet;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/browserAnnotationAssets.ts";
pub const TS_LINES: usize = 23;

pub const TS_FUNCTIONS: &[&str] = &["collectStoredBrowserAssetIds"];

pub trait Storage {
    fn len(&self) -> usize;
    fn key(&self, index: usize) -> Result<Option<String>, String>;
    fn get_item(&self, key: &str) -> Result<Option<String>, String>;
}

pub fn is_browser_reference_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 256
        && value.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == ':')
}

pub fn collect_stored_browser_asset_ids(storage: &dyn Storage) -> Result<Vec<String>, String> {
    let mut retained: BTreeSet<String> = BTreeSet::new();
    for i in 0..storage.len() {
        let key = storage
            .key(i)?
            .ok_or_else(|| "Storage changed during collection".to_string())?;
        let raw = storage
            .get_item(&key)?
            .ok_or_else(|| "Storage changed during collection".to_string())?;
        if !raw.contains("browserAssetId") {
            continue;
        }
        let root: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
        let mut pending = vec![root];
        while let Some(value) = pending.pop() {
            if let Some(obj) = value.as_object() {
                for (field, item) in obj {
                    if field == "browserAssetId" {
                        if let Some(id) = item.as_str() {
                            if is_browser_reference_id(id) {
                                retained.insert(id.to_string());
                            }
                        }
                    } else if item.is_object() || item.is_array() {
                        pending.push(item.clone());
                    }
                }
            } else if let Some(arr) = value.as_array() {
                for item in arr {
                    if item.is_object() || item.is_array() {
                        pending.push(item.clone());
                    }
                }
            }
        }
    }
    if retained.len() > 100_000 {
        return Err("Too many retained browser assets".into());
    }
    Ok(retained.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::collect_stored_browser_asset_ids;
    use super::Storage;

    struct Mem(Vec<(String, String)>);
    impl Storage for Mem {
        fn len(&self) -> usize { self.0.len() }
        fn key(&self, i: usize) -> Result<Option<String>, String> { Ok(self.0.get(i).map(|(k, _)| k.clone())) }
        fn get_item(&self, k: &str) -> Result<Option<String>, String> {
            Ok(self.0.iter().find(|(key, _)| key == k).map(|(_, v)| v.clone()))
        }
    }

    #[test]
    fn collects_nested_asset_ids_deduped() {
        let store = Mem(vec![
            ("a".into(), r#"{"browserAssetId":"id1","nested":{"browserAssetId":"id2"}}"#.into()),
            ("b".into(), r#"{"browserAssetId":"id1"}"#.into()),
            ("c".into(), "plain".into()),
        ]);
        assert_eq!(collect_stored_browser_asset_ids(&store).unwrap(), vec!["id1", "id2"]);
    }
}