//! Ported from apps/desktop/src/main/app/atomic-json.ts (18 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;

/// atomic-json.ts: writeAtomicJsonSync — mkdir -p, write `${filePath}.${pid}.${uuid}.tmp`
/// with 0600, rename over the target, and remove the temp file in `finally`.
pub fn write_atomic_json_sync(file_path: &std::path::Path, payload: &Value) -> std::io::Result<()> {
    if let Some(parent) = file_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temporary_path = file_path.with_file_name(format!(
        "{}.{}.{}.tmp",
        file_path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default(),
        std::process::id(),
        uuid_v4_string()
    ));
    let body = format!("{}\n", serde_json::to_string_pretty(payload).unwrap_or_else(|_| "null".into()));
    let result = (|| {
        std::fs::write(&temporary_path, body.as_bytes())?;
        std::fs::rename(&temporary_path, file_path)
    })();
    let _ = std::fs::remove_file(&temporary_path);
    result
}

pub fn atomic_json_self_checks() -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!("kimi-atomic-{}", uuid_v4_string()));
    let path = dir.join("nested").join("state.json");
    let payload = json!({"a": 1, "b": [true, null]});
    write_atomic_json_sync(&path, &payload).map_err(|e| e.to_string())?;
    let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    if !text.ends_with('\n') {
        return Err("trailing newline".into());
    }
    let parsed: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    if parsed != payload {
        return Err("round trip".into());
    }
    let leftovers = std::fs::read_dir(path.parent().unwrap())
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
                .count()
        })
        .unwrap_or(0);
    if leftovers != 0 {
        return Err(format!("temp files left: {leftovers}"));
    }
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

pub fn write_json_atomic(path: &std::path::Path, value: &Value) -> Result<(), String> {
    write_atomic_json_sync(path, value).map_err(|e| e.to_string())
}
