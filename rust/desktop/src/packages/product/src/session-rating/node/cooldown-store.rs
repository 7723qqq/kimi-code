//! Port of `packages/product/src/session-rating/node/cooldown-store.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub const TS_SOURCE: &str = "packages/product/src/session-rating/node/cooldown-store.ts";
pub const TS_LINES: usize = 42;

pub const RATING_COOLDOWN_FILE_NAME: &str = "feedback-survey-state.json";

pub trait RatingCooldownStore {
    fn read(&self) -> Option<f64>;
    fn write(&self, last_shown_time: f64);
}

pub struct FileCooldownStore {
    file_path: PathBuf,
}

impl RatingCooldownStore for FileCooldownStore {
    fn read(&self) -> Option<f64> {
        let text = std::fs::read_to_string(&self.file_path).ok()?;
        let value: Value = serde_json::from_str(&text).ok()?;
        let obj = value.as_object()?;
        if obj.get("version")?.as_i64()? != 1 {
            return None;
        }
        let t = obj.get("last_shown_time")?.as_f64()?;
        if t.is_finite() { Some(t) } else { None }
    }

    fn write(&self, last_shown_time: f64) {
        let state = json!({"version": 1, "last_shown_time": last_shown_time});
        if let Some(parent) = self.file_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string_pretty(&state) {
            let tmp = self.file_path.with_extension("json.tmp");
            if std::fs::write(&tmp, text).is_ok() {
                let _ = std::fs::rename(&tmp, &self.file_path);
            }
        }
    }
}

pub fn rating_cooldown_file(data_dir: &Path) -> FileCooldownStore {
    FileCooldownStore { file_path: data_dir.join(RATING_COOLDOWN_FILE_NAME) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn reads_writes_and_ignores_bad_state() {
        let dir = std::env::temp_dir().join(format!("kimi-cooldown-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let store = rating_cooldown_file(&dir);
        assert_eq!(store.read(), None);
        store.write(1234.0);
        assert_eq!(store.read(), Some(1234.0));
        std::fs::write(dir.join(RATING_COOLDOWN_FILE_NAME), r#"{"version":2,"last_shown_time":5}"#).unwrap();
        assert_eq!(store.read(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}