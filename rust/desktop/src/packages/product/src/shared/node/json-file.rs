//! Port of packages/product/src/shared/node/json-file.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/product/src/shared/node/json-file.ts";

fn is_not_found(error: &std::io::Error) -> bool {
    error.kind() == std::io::ErrorKind::NotFound
}

fn temp_path_for(file_path: &Path) -> PathBuf {
    let name = file_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let nonce = format!(
        "{}.{}.{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0),
        &uuid_v4_string().replace('-', "")[..8]
    );
    file_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(format!(".{name}.{nonce}.tmp"))
}

/// Read JSON; `Ok(None)` on ENOENT. Caller validates against its schema.
pub fn read_json_file(file_path: &Path) -> std::io::Result<Option<Value>> {
    let raw = match std::fs::read_to_string(file_path) {
        Ok(raw) => raw,
        Err(error) if is_not_found(&error) => return Ok(None),
        Err(error) => return Err(error),
    };
    serde_json::from_str(&raw)
        .map(Some)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

pub fn write_json_file(file_path: &Path, value: &Value) -> std::io::Result<()> {
    if let Some(parent) = file_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp_path = temp_path_for(file_path);
    let body = format!("{}\n", serde_json::to_string_pretty(value).unwrap_or_else(|_| "null".into()));
    let result = std::fs::write(&tmp_path, body).and_then(|_| std::fs::rename(&tmp_path, file_path));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp_path);
    }
    result
}

pub fn write_json_file_sync(file_path: &Path, value: &Value) -> std::io::Result<()> {
    write_json_file(file_path, value)
}

#[cfg(test)]
mod tests {
    use crate::prelude::json;
    use crate::prelude::uuid_v4_string;
    use super::{TS_SOURCE, read_json_file, write_json_file, write_json_file_sync};

    #[core::prelude::v1::test]
    fn read_missing_is_none_and_round_trips() {
        let dir = std::env::temp_dir().join(format!("kimi-json-{}", uuid_v4_string()));
        let path = dir.join("nested").join("state.json");
        assert!(read_json_file(&path).unwrap().is_none());
        write_json_file(&path, &json!({"a": 1})).unwrap();
        assert_eq!(read_json_file(&path).unwrap(), Some(json!({"a": 1})));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.ends_with('\n'));
        let _ = std::fs::remove_dir_all(&dir);
    }
}