//! Ported from apps/desktop/src/main/release/stable-settings-import.ts (120 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use crate::release::release_channel::is_canary_version;
use std::path::{Path, PathBuf};

pub const STABLE_USERDATA_NAME: &str = "kimi-code-app";
pub const LOCAL_STORAGE_LEVELDB: &str = "Local Storage/leveldb";
pub const MARKER_NAME: &str = ".stable-ui-settings-import.json";
pub const BACKUP_DIR_NAME: &str = "leveldb.bak";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StableImportPrecheck {
    Ok,
    Unavailable,
    NoStableData,
    StableRunning,
}

impl StableImportPrecheck {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Unavailable => "unavailable",
            Self::NoStableData => "no-stable-data",
            Self::StableRunning => "stable-running",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StableImportMarker {
    pub source_dir: String,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StableImportOutcome {
    pub ok: bool,
    pub backed_up: bool,
    pub error: Option<String>,
}

pub fn is_stable_app_running(stable_running: bool) -> bool {
    stable_running
}

pub fn consume_pending_stable_import(
    version: &str,
    platform: &str,
    app_data_dir: &str,
    user_data_dir: &Path,
    stable_running: bool,
) -> Option<StableImportOutcome> {
    if stable_settings_precheck(version, platform, app_data_dir, stable_running) != StableImportPrecheck::Ok {
        return None;
    }
    let marker = consume_import_marker(user_data_dir)?;
    Some(perform_stable_settings_import(user_data_dir, &marker.source_dir))
}

/// stable-settings-import.ts: stableUserDataDir
pub fn stable_user_data_dir(app_data_dir: &str) -> PathBuf {
    Path::new(app_data_dir).join(STABLE_USERDATA_NAME)
}

/// stable-settings-import.ts: canImportStableSettings — canary on macOS only.
pub fn can_import_stable_settings(version: &str, platform: &str) -> bool {
    is_canary_version(version) && platform == "darwin"
}

/// stable-settings-import.ts: stableSettingsPrecheck
pub fn stable_settings_precheck(
    version: &str,
    platform: &str,
    app_data_dir: &str,
    stable_running: bool,
) -> StableImportPrecheck {
    if !can_import_stable_settings(version, platform) {
        return StableImportPrecheck::Unavailable;
    }
    if !stable_user_data_dir(app_data_dir).join(LOCAL_STORAGE_LEVELDB).exists() {
        return StableImportPrecheck::NoStableData;
    }
    if stable_running {
        return StableImportPrecheck::StableRunning;
    }
    StableImportPrecheck::Ok
}

/// stable-settings-import.ts: writeImportMarker
pub fn write_import_marker(user_data_dir: &Path, source_dir: &str) -> std::io::Result<()> {
    let marker = json!({
        "sourceDir": source_dir,
        "createdAt": chrono_now_iso(),
    });
    std::fs::write(user_data_dir.join(MARKER_NAME), serde_json::to_vec(&marker).unwrap_or_default())
}

fn chrono_now_iso() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let secs = now.as_secs() as i64;
    let (year, month, day, hour, minute) = local_civil_from_unix_secs(secs);
    let second = secs.rem_euclid(60);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.000Z")
}

/// stable-settings-import.ts: consumeImportMarker — reads and deletes the
/// marker; a malformed marker still gets removed and yields None.
pub fn consume_import_marker(user_data_dir: &Path) -> Option<StableImportMarker> {
    let path = user_data_dir.join(MARKER_NAME);
    if !path.exists() {
        return None;
    }
    let raw = std::fs::read_to_string(&path).unwrap_or_default();
    let _ = std::fs::remove_file(&path);
    let parsed: Value = serde_json::from_str(&raw).ok()?;
    let obj = parsed.as_object()?;
    let source_dir = obj.get("sourceDir")?.as_str()?;
    if source_dir.is_empty() {
        return None;
    }
    Some(StableImportMarker {
        source_dir: source_dir.to_string(),
        created_at: obj.get("createdAt").and_then(|v| v.as_str()).unwrap_or("").to_string(),
    })
}

/// stable-settings-import.ts: performStableSettingsImport — backs up the
/// destination leveldb to `leveldb.bak`, then copies the stable one in.
pub fn perform_stable_settings_import(user_data_dir: &Path, source_dir: &str) -> StableImportOutcome {
    let source = Path::new(source_dir).join(LOCAL_STORAGE_LEVELDB);
    let dest = user_data_dir.join(LOCAL_STORAGE_LEVELDB);
    if !source.exists() {
        return StableImportOutcome {
            ok: false,
            backed_up: false,
            error: Some(format!("stable localStorage not found: {}", source.to_string_lossy())),
        };
    }
    let mut backed_up = false;
    if dest.exists() {
        let backup = dest.parent().map(|p| p.join(BACKUP_DIR_NAME)).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&backup);
        if std::fs::rename(&dest, &backup).is_ok() {
            backed_up = true;
        }
    }
    if let Some(parent) = dest.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    match copy_dir(&source, &dest) {
        Ok(()) => StableImportOutcome { ok: true, backed_up, error: None },
        Err(error) => StableImportOutcome { ok: false, backed_up, error: Some(error) },
    }
}

fn copy_dir(source: &Path, dest: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dest).map_err(|e| e.to_string())?;
    for entry in std::fs::read_dir(source).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        let target = dest.join(entry.file_name());
        if path.is_dir() {
            copy_dir(&path, &target)?;
        } else {
            std::fs::copy(&path, &target).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

pub fn stable_settings_import_self_checks() -> Result<(), String> {
    if !can_import_stable_settings("1.2.3-canary.1", "darwin") {
        return Err("canary darwin".into());
    }
    if can_import_stable_settings("1.2.3", "darwin") || can_import_stable_settings("1.2.3-canary.1", "win32") {
        return Err("precheck gate".into());
    }
    let base = std::env::temp_dir().join(format!("kimi-stable-import-{}", uuid_v4_string()));
    let app_data = base.join("appdata");
    let stable = base.join("stable");
    let leveldb = stable.join(LOCAL_STORAGE_LEVELDB);
    std::fs::create_dir_all(&leveldb).map_err(|e| e.to_string())?;
    std::fs::write(leveldb.join("000001.log"), b"data").map_err(|e| e.to_string())?;
    let app_data_text = app_data.to_string_lossy().to_string();
    if stable_settings_precheck("1.2.3-canary.1", "darwin", &app_data_text, false) != StableImportPrecheck::NoStableData {
        return Err("no stable data".into());
    }
    let user_data = stable_user_data_dir(&app_data_text);
    std::fs::create_dir_all(user_data.join(LOCAL_STORAGE_LEVELDB)).map_err(|e| e.to_string())?;
    if stable_settings_precheck("1.2.3-canary.1", "darwin", &app_data_text, false) != StableImportPrecheck::Ok {
        return Err("ok precheck".into());
    }
    if stable_settings_precheck("1.2.3-canary.1", "darwin", &app_data_text, true) != StableImportPrecheck::StableRunning {
        return Err("running precheck".into());
    }
    write_import_marker(&user_data, &stable.to_string_lossy()).map_err(|e| e.to_string())?;
    let marker = consume_import_marker(&user_data).ok_or_else(|| "marker".to_string())?;
    if marker.source_dir != stable.to_string_lossy() || marker.created_at.is_empty() {
        return Err("marker content".into());
    }
    if consume_import_marker(&user_data).is_some() {
        return Err("marker must be consumed".into());
    }
    std::fs::write(user_data.join(MARKER_NAME), b"not json").map_err(|e| e.to_string())?;
    if consume_import_marker(&user_data).is_some() {
        return Err("malformed marker".into());
    }
    if user_data.join(MARKER_NAME).exists() {
        return Err("malformed marker must be removed".into());
    }
    let outcome = perform_stable_settings_import(&user_data, &stable.to_string_lossy());
    if !outcome.ok || !outcome.backed_up {
        return Err(format!("import outcome: {outcome:?}"));
    }
    if !user_data.join(LOCAL_STORAGE_LEVELDB).join("000001.log").exists() {
        return Err("copied leveldb".into());
    }
    if !user_data.join(LOCAL_STORAGE_LEVELDB).parent().unwrap().join(BACKUP_DIR_NAME).exists() {
        return Err("backup dir".into());
    }
    let missing = perform_stable_settings_import(&user_data, &base.join("nope").to_string_lossy());
    if missing.ok || missing.error.is_none() {
        return Err("missing source".into());
    }
    let _ = std::fs::remove_dir_all(&base);
    Ok(())
}
