//! Ported from apps/desktop/src/main/release/pr-preview-state.ts (359 lines).
//! Paths, the persisted-state parser, the rollback notice and the bundle
//! integrity checks; the compatibility fingerprint comparison stays in the
//! start flow.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::app::atomic_json::write_atomic_json_sync;
use crate::apps::desktop::src::main::release::pr_preview::check_bundle_compatibility;
use crate::apps::desktop::src::shared::pr_preview::{
    as_pr_preview_active_info, as_pr_preview_manifest, as_pr_preview_update_info,
    normalize_active_pr_preview_update, HostCompatFingerprint, PrPreviewUpdateInfo,
};
use crate::prelude::*;
use std::path::{Path, PathBuf};

pub const MAX_BOOT_FAILURES_BEFORE_ROLLBACK: u32 = 2;
pub const MAX_CACHED_PREVIEW_BUNDLES: usize = 3;

/// pr-preview-state.ts: the four directory helpers.
pub fn pr_preview_root_dir(user_data_dir: &str) -> PathBuf {
    Path::new(user_data_dir).join("pr-preview")
}

pub fn pr_preview_state_path(user_data_dir: &str) -> PathBuf {
    pr_preview_root_dir(user_data_dir).join("state.json")
}

pub fn pr_preview_bundles_dir(user_data_dir: &str) -> PathBuf {
    pr_preview_root_dir(user_data_dir).join("bundles")
}

pub fn pr_preview_staging_dir(user_data_dir: &str) -> PathBuf {
    pr_preview_root_dir(user_data_dir).join("staging")
}

/// pr-preview-state.ts: prPreviewBundleDir — the SHA must be 40 lowercase hex.
pub fn pr_preview_bundle_dir(user_data_dir: &str, commit_sha: &str) -> Result<PathBuf, String> {
    let safe = commit_sha.to_ascii_lowercase();
    if safe.len() != 40 || !safe.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(format!("Invalid commit SHA: {commit_sha}"));
    }
    Ok(pr_preview_bundles_dir(user_data_dir).join(safe))
}

/// pr-preview-state.ts: emptyPersistedPrPreviewState
pub fn empty_persisted_pr_preview_state() -> Value {
    json!({
        "schemaVersion": 1,
        "active": null,
        "bootFailures": 0,
        "lastRollback": null,
    })
}

pub fn pr_preview_update_info_to_value(update: &PrPreviewUpdateInfo) -> Value {
    json!({
        "latestCommitSha": update.latest_commit_sha,
        "latestShortSha": update.latest_short_sha,
        "phase": update.phase.as_str(),
    })
}

/// pr-preview-state.ts: readPersistedPrPreviewState — a missing or malformed
/// file yields the empty state; `bootFailures` must be a non-negative integer.
/// Validates and normalizes `update` against `active` and omits it when absent.
pub fn read_persisted_pr_preview_state(user_data_dir: &str) -> Value {
    let path = pr_preview_state_path(user_data_dir);
    if !path.exists() {
        return empty_persisted_pr_preview_state();
    }
    let Ok(raw) = std::fs::read_to_string(&path) else {
        return empty_persisted_pr_preview_state();
    };
    let Ok(parsed) = serde_json::from_str::<Value>(&raw) else {
        return empty_persisted_pr_preview_state();
    };
    let Some(obj) = parsed.as_object() else {
        return empty_persisted_pr_preview_state();
    };
    let boot_failures = obj
        .get("bootFailures")
        .and_then(|v| v.as_i64())
        .filter(|n| *n >= 0)
        .unwrap_or(0);
    let active_value = match obj.get("active") {
        Some(Value::Null) | None => Value::Null,
        Some(active) => active.clone(),
    };
    let active_info = as_pr_preview_active_info(&active_value);
    let parsed_update = obj.get("update").and_then(as_pr_preview_update_info);
    let update = normalize_active_pr_preview_update(active_info.as_ref(), parsed_update.as_ref());

    let mut out = serde_json::Map::new();
    out.insert("schemaVersion".into(), json!(1));
    out.insert("active".into(), active_value);
    out.insert("bootFailures".into(), json!(boot_failures));
    if let Some(error) = obj.get("lastBootError").and_then(|v| v.as_str()) {
        out.insert("lastBootError".into(), json!(error));
    }
    out.insert(
        "lastRollback".into(),
        match obj.get("lastRollback") {
            Some(Value::Null) | None => Value::Null,
            Some(rollback) => rollback.clone(),
        },
    );
    if let Some(update) = update {
        out.insert("update".into(), pr_preview_update_info_to_value(&update));
    }
    if active_info.is_some() {
        if let Some(native) = obj.get("native").filter(|value| value.is_object()) {
            out.insert("native".into(), native.clone());
        }
    }
    Value::Object(out)
}

/// pr-preview-state.ts: writePersistedPrPreviewState
pub fn write_persisted_pr_preview_state(user_data_dir: &str, state: &Value) -> Result<(), String> {
    write_atomic_json_sync(&pr_preview_state_path(user_data_dir), state).map_err(|e| e.to_string())
}

/// pr-preview-state.ts: buildRollbackNotice — the detail is trimmed and capped
/// at 500 chars, and omitted when blank.
pub fn build_rollback_notice(
    active: &Value,
    reason: &str,
    detail: Option<&str>,
    rolled_back_at: &str,
) -> Value {
    let mut out = serde_json::Map::new();
    for key in ["pr", "commitSha", "shortSha", "branch"] {
        if let Some(value) = active.get(key) {
            out.insert(key.into(), value.clone());
        }
    }
    if let Some(title) = active.get("title") {
        out.insert("title".into(), title.clone());
    }
    out.insert("reason".into(), json!(reason));
    if let Some(detail) = detail.map(|d| d.trim()).filter(|d| !d.is_empty()) {
        let capped: String = detail.chars().take(500).collect();
        out.insert("detail".into(), json!(capped));
    }
    out.insert("rolledBackAt".into(), json!(rolled_back_at));
    Value::Object(out)
}

/// pr-preview-state.ts: readBundleManifestSync
pub fn read_bundle_manifest_sync(bundle_dir: &Path) -> Option<Value> {
    let path = bundle_dir.join("manifest.json");
    let raw = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&raw).ok()
}

/// pr-preview-state.ts: verifyBundleFilesSync — manifest.json, out/main.cjs,
/// out/preload.cjs and desktop-dist/index.html must all be regular files.
pub fn verify_bundle_files_sync(bundle_dir: &Path) -> bool {
    [
        "manifest.json",
        "out/main.cjs",
        "out/preload.cjs",
        "desktop-dist/index.html",
    ]
    .iter()
    .all(|parts| bundle_dir.join(parts).is_file())
}

/// pr-preview-state.ts: inspectCachedBundlesSync — one row per bundle dir that
/// passes verifyBundleFilesSync.
pub fn inspect_cached_bundles_sync(user_data_dir: &str) -> Vec<(String, String, i64, i64)> {
    let Ok(entries) = std::fs::read_dir(pr_preview_bundles_dir(user_data_dir)) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let sha = entry.file_name().to_string_lossy().to_string();
        if !verify_bundle_files_sync(&path) {
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        let mtime_ms = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        out.push((sha, path.to_string_lossy().to_string(), mtime_ms, dir_size(&path)));
    }
    out
}

fn dir_size(dir: &Path) -> i64 {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .map(|entry| {
            let path = entry.path();
            if path.is_dir() {
                dir_size(&path)
            } else {
                entry.metadata().map(|m| m.len() as i64).unwrap_or(0)
            }
        })
        .sum()
}

fn directory_bytes_sync(dir_path: &Path) -> i64 {
    dir_size(dir_path)
}

/// pr-preview-state.ts: findLatestCompatibleCachedBundleForPrSync — ranks
/// compatible cached bundles for `pr` by manifest `builtAt` (falling back to mtime).
pub fn find_latest_compatible_cached_bundle_for_pr_sync(
    user_data_dir: &str,
    pr: u64,
    host_compat: &HostCompatFingerprint,
    platform: &str,
    arch: &str,
) -> Option<String> {
    let mut candidates: Vec<(i64, String, String)> = Vec::new();
    for (_sha, bundle_dir, mtime_ms, _bytes) in inspect_cached_bundles_sync(user_data_dir) {
        let path = Path::new(&bundle_dir);
        let Some(manifest_raw) = read_bundle_manifest_sync(path) else {
            continue;
        };
        let Some(manifest) = as_pr_preview_manifest(&manifest_raw) else {
            continue;
        };
        if manifest.pr != pr {
            continue;
        }
        if !check_bundle_compatibility(path, &manifest, host_compat, platform, arch).ok {
            continue;
        }
        candidates.push((mtime_ms, manifest.built_at, bundle_dir));
    }
    candidates.sort_by(|a, b| match (a.1.as_str(), b.1.as_str()) {
        (la, lb) if !la.is_empty() && !lb.is_empty() => lb.cmp(la).then_with(|| b.0.cmp(&a.0)),
        _ => b.0.cmp(&a.0),
    });
    candidates.into_iter().next().map(|(_, _, dir)| dir)
}

/// pr-preview-state.ts: pruneCachedBundlesSync — keep the newest
/// MAX_CACHED_PREVIEW_BUNDLES and return the removed SHAs.
pub fn prune_cached_bundles_sync(user_data_dir: &str) -> Vec<String> {
    let mut bundles = inspect_cached_bundles_sync(user_data_dir);
    bundles.sort_by(|a, b| b.2.cmp(&a.2));
    let mut removed = Vec::new();
    for (sha, path, _, _) in bundles.into_iter().skip(MAX_CACHED_PREVIEW_BUNDLES) {
        if std::fs::remove_dir_all(&path).is_ok() {
            removed.push(sha);
        }
    }
    removed
}

pub fn pr_preview_state_self_checks() -> Result<(), String> {
    let base = std::env::temp_dir().join(format!("kimi-pr-preview-{}", uuid_v4_string()));
    let base_text = base.to_string_lossy().to_string();
    if pr_preview_root_dir(&base_text) != base.join("pr-preview") {
        return Err("root dir".into());
    }
    if pr_preview_state_path(&base_text) != base.join("pr-preview").join("state.json") {
        return Err("state path".into());
    }
    if pr_preview_staging_dir(&base_text) != base.join("pr-preview").join("staging") {
        return Err("staging".into());
    }
    if pr_preview_bundle_dir(&base_text, "ABC").is_ok() {
        return Err("short sha".into());
    }
    if pr_preview_bundle_dir(&base_text, &"g".repeat(40)).is_ok() {
        return Err("non hex sha".into());
    }
    let sha = "a".repeat(40);
    if pr_preview_bundle_dir(&base_text, &sha.to_uppercase()).map(|p| p.ends_with(&sha)) != Ok(true) {
        return Err("sha lowercased".into());
    }
    let empty = empty_persisted_pr_preview_state();
    if empty.get("schemaVersion").and_then(|v| v.as_i64()) != Some(1) || empty.get("bootFailures").and_then(|v| v.as_i64()) != Some(0) {
        return Err("empty state".into());
    }
    if read_persisted_pr_preview_state(&base_text) != empty {
        return Err("missing state".into());
    }
    std::fs::create_dir_all(pr_preview_root_dir(&base_text)).map_err(|e| e.to_string())?;
    std::fs::write(pr_preview_state_path(&base_text), b"not json").map_err(|e| e.to_string())?;
    if read_persisted_pr_preview_state(&base_text) != empty {
        return Err("malformed state".into());
    }
    std::fs::write(
        pr_preview_state_path(&base_text),
        br#"{"schemaVersion":1,"active":{"pr":7},"bootFailures":-3,"lastRollback":null}"#,
    )
    .map_err(|e| e.to_string())?;
    let parsed = read_persisted_pr_preview_state(&base_text);
    if parsed.get("bootFailures").and_then(|v| v.as_i64()) != Some(0) {
        return Err("negative bootFailures".into());
    }
    if parsed.get("active").and_then(|v| v.get("pr")).and_then(|v| v.as_i64()) != Some(7) {
        return Err("active kept".into());
    }
    write_persisted_pr_preview_state(&base_text, &json!({"schemaVersion":1,"active":null,"bootFailures":2,"lastRollback":null}))
        .map_err(|e| e.to_string())?;
    if read_persisted_pr_preview_state(&base_text).get("bootFailures").and_then(|v| v.as_i64()) != Some(2) {
        return Err("round trip".into());
    }
    let notice = build_rollback_notice(
        &json!({"pr":7,"commitSha":"abc","shortSha":"abc","branch":"b","title":"t"}),
        "boot-failed",
        Some("  boom  "),
        "2026-01-01T00:00:00.000Z",
    );
    if notice.get("detail").and_then(|v| v.as_str()) != Some("boom") || notice.get("reason").and_then(|v| v.as_str()) != Some("boot-failed") {
        return Err(format!("notice: {notice}"));
    }
    let blank = build_rollback_notice(&json!({"pr":7,"commitSha":"abc","shortSha":"abc","branch":"b"}), "r", Some("   "), "t");
    if blank.get("detail").is_some() || blank.get("title").is_some() {
        return Err("blank detail / missing title".into());
    }
    let long = build_rollback_notice(&json!({"pr":7,"commitSha":"abc","shortSha":"abc","branch":"b"}), "r", Some(&"x".repeat(600)), "t");
    if long.get("detail").and_then(|v| v.as_str()).map(|s| s.chars().count()) != Some(500) {
        return Err("detail cap".into());
    }
    let bundle = pr_preview_bundles_dir(&base_text).join(&sha);
    if verify_bundle_files_sync(&bundle) {
        return Err("missing bundle".into());
    }
    std::fs::create_dir_all(bundle.join("out")).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(bundle.join("desktop-dist")).map_err(|e| e.to_string())?;
    for rel in ["manifest.json", "out/main.cjs", "out/preload.cjs", "desktop-dist/index.html"] {
        std::fs::write(bundle.join(rel), b"x").map_err(|e| e.to_string())?;
    }
    if !verify_bundle_files_sync(&bundle) {
        return Err("bundle verified".into());
    }
    if read_bundle_manifest_sync(&bundle).is_none() {
        return Err("manifest read".into());
    }
    let bundles = inspect_cached_bundles_sync(&base_text);
    if bundles.len() != 1 || bundles[0].0 != sha {
        return Err(format!("inspect: {bundles:?}"));
    }
    let removed = prune_cached_bundles_sync(&base_text);
    if !removed.is_empty() {
        return Err("nothing to prune".into());
    }
    let _ = std::fs::remove_dir_all(&base);
    Ok(())
}
