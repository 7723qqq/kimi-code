//! Ported from apps/desktop/src/main/diagnostics/log-retention.ts (157 lines).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;
use std::path::{Path, PathBuf};

pub const DAY_MS: i64 = 86_400_000;
pub const DIAGNOSTICS_RETENTION_MS: i64 = 30 * DAY_MS;
pub const MAX_INCIDENT_FILES: usize = 20;
pub const MAX_CRASH_DUMPS: usize = 10;
pub const MAX_CRASH_DUMP_BYTES: i64 = 50 * 1024 * 1024;
pub const MAX_NATIVE_TRACE_FILES: usize = 10;
pub const MAX_NATIVE_TRACE_BYTES: i64 = 256 * 1024 * 1024;
pub const FIRST_PRUNE_DELAY_MS: i64 = 60_000;
pub const PRUNE_INTERVAL_MS: i64 = DAY_MS;
pub const CRASH_DUMP_SCAN_DEPTH: i32 = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagnosticFile {
    pub path: String,
    pub mtime_ms: i64,
    pub size: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetentionLimits {
    pub max_age_ms: i64,
    pub max_files: Option<usize>,
    pub max_total_bytes: Option<i64>,
}

/// log-retention.ts: selectExpiredFiles — newest first; a file is dropped when
/// it is too old, the file count is exhausted, or the byte budget (which never
/// drops the newest file) would be exceeded.
pub fn select_expired_files(files: &[DiagnosticFile], now: i64, limits: RetentionLimits) -> Vec<String> {
    let mut sorted: Vec<&DiagnosticFile> = files.iter().collect();
    sorted.sort_by(|a, b| b.mtime_ms.cmp(&a.mtime_ms));
    let mut expired = Vec::new();
    let mut kept_files = 0usize;
    let mut kept_bytes = 0i64;
    for file in sorted {
        let too_old = now - file.mtime_ms > limits.max_age_ms;
        let too_many = limits.max_files.map(|max| kept_files >= max).unwrap_or(false);
        let too_large = limits
            .max_total_bytes
            .map(|max| kept_files > 0 && kept_bytes + file.size > max)
            .unwrap_or(false);
        if too_old || too_many || too_large {
            expired.push(file.path.clone());
        } else {
            kept_files += 1;
            kept_bytes += file.size;
        }
    }
    expired
}

/// log-retention.ts: rotatedLogIndex — `<MAIN_LOG_FILE>.<digits>`.
pub fn rotated_log_index(name: &str, main_log_file: &str) -> Option<i64> {
    let prefix = format!("{main_log_file}.");
    let suffix = name.strip_prefix(&prefix)?;
    if suffix.is_empty() || !suffix.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    suffix.parse::<i64>().ok()
}

fn stat_files(dir: &Path, accept: impl Fn(&str) -> bool) -> Vec<DiagnosticFile> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !accept(&name) {
            continue;
        }
        let Ok(metadata) = std::fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if !metadata.is_file() {
            continue;
        }
        out.push(DiagnosticFile {
            path: entry.path().to_string_lossy().to_string(),
            mtime_ms: metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0),
            size: metadata.len() as i64,
        });
    }
    out
}

/// log-retention.ts: listCrashDumps — `.dmp` files, recursing up to `depth`.
pub fn list_crash_dumps(root: &Path, depth: i32) -> Vec<DiagnosticFile> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let Ok(metadata) = std::fs::symlink_metadata(&path) else { continue; };
        if metadata.file_type().is_symlink() { continue; }
        if metadata.is_dir() {
            if depth > 0 {
                out.extend(list_crash_dumps(&path, depth - 1));
            }
            continue;
        }
        if !metadata.is_file() || !(name.ends_with(".dmp") || (name.starts_with("native-") && name.ends_with("-signal.json"))) {
            continue;
        }
        out.push(DiagnosticFile {
            path: path.to_string_lossy().to_string(),
            mtime_ms: metadata
                .modified()
                .ok()
                .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0),
            size: metadata.len() as i64,
        });
    }
    out
}

/// log-retention.ts: pruneDiagnosticFiles — returns the removal count.
pub fn prune_diagnostic_files(now: i64, roots: &[PathBuf], main_log_file: &str, incidents_dir: &str, crash_dumps_dir: &str) -> usize {
    let mut rotated_logs: Vec<DiagnosticFile> = Vec::new();
    let mut incidents: Vec<DiagnosticFile> = Vec::new();
    let mut dumps: Vec<DiagnosticFile> = Vec::new();
    let mut traces: Vec<DiagnosticFile> = Vec::new();
    let mut seen: Vec<PathBuf> = Vec::new();
    for root in roots {
        if seen.contains(root) {
            continue;
        }
        seen.push(root.clone());
        rotated_logs.extend(stat_files(root, |name| rotated_log_index(name, main_log_file).is_some()));
        incidents.extend(stat_files(&root.join(incidents_dir), |name| name.ends_with(".json")));
        dumps.extend(list_crash_dumps(&root.join(crash_dumps_dir), CRASH_DUMP_SCAN_DEPTH));
        traces.extend(stat_files(&root.join("traces"), |name| name.starts_with("native-") && name.ends_with(".pftrace")));
    }
    let mut removals: Vec<String> = Vec::new();
    for file in &rotated_logs {
        let index = Path::new(&file.path)
            .file_name()
            .map(|n| rotated_log_index(&n.to_string_lossy(), main_log_file).unwrap_or(0))
            .unwrap_or(0);
        if index > MAX_ROTATED_LOGS as i64 {
            removals.push(file.path.clone());
        }
    }
    removals.extend(select_expired_files(&rotated_logs, now, RetentionLimits { max_age_ms: DIAGNOSTICS_RETENTION_MS, max_files: None, max_total_bytes: None }));
    removals.extend(select_expired_files(
        &incidents,
        now,
        RetentionLimits { max_age_ms: DIAGNOSTICS_RETENTION_MS, max_files: Some(MAX_INCIDENT_FILES), max_total_bytes: None },
    ));
    removals.extend(select_expired_files(
        &dumps,
        now,
        RetentionLimits {
            max_age_ms: DIAGNOSTICS_RETENTION_MS,
            max_files: Some(MAX_CRASH_DUMPS),
            max_total_bytes: Some(MAX_CRASH_DUMP_BYTES),
        },
    ));
    removals.extend(select_expired_files(&traces, now, RetentionLimits { max_age_ms: DIAGNOSTICS_RETENTION_MS, max_files: Some(MAX_NATIVE_TRACE_FILES), max_total_bytes: Some(MAX_NATIVE_TRACE_BYTES) }));
    removals.sort();
    removals.dedup();
    let mut removed = 0;
    for path in &removals {
        match std::fs::remove_file(path) {
            Ok(()) => removed += 1,
            Err(error) => crate::diagnostics::log::warn(&format!("Could not prune diagnostic file {path}: {error}")),
        }
    }
    removed
}

pub const MAX_ROTATED_LOGS: usize = 5;

pub fn log_retention_self_checks() -> Result<(), String> {
    let files = vec![
        DiagnosticFile { path: "a".into(), mtime_ms: 1000, size: 100 },
        DiagnosticFile { path: "b".into(), mtime_ms: 900, size: 100 },
        DiagnosticFile { path: "c".into(), mtime_ms: 800, size: 100 },
    ];
    let expired = select_expired_files(&files, 10_000, RetentionLimits { max_age_ms: 100, max_files: None, max_total_bytes: None });
    if expired != vec!["a".to_string(), "b".to_string(), "c".to_string()] {
        return Err(format!("age: {expired:?}"));
    }
    let expired = select_expired_files(&files, 1000, RetentionLimits { max_age_ms: 10_000, max_files: Some(2), max_total_bytes: None });
    if expired != vec!["c".to_string()] {
        return Err(format!("count: {expired:?}"));
    }
    let expired = select_expired_files(&files, 1000, RetentionLimits { max_age_ms: 10_000, max_files: None, max_total_bytes: Some(150) });
    if expired != vec!["b".to_string(), "c".to_string()] {
        return Err(format!("bytes: {expired:?}"));
    }
    if !select_expired_files(&files, 1000, RetentionLimits { max_age_ms: 10_000, max_files: None, max_total_bytes: Some(300) }).is_empty() {
        return Err("within budget".into());
    }
    if rotated_log_index("main.log.0", "main.log") != Some(0) || rotated_log_index("main.log.12", "main.log") != Some(12) {
        return Err("rotated index".into());
    }
    for bad in ["main.log", "main.log.x", "main.log.1.2", "other.log.1", "main.log."] {
        if rotated_log_index(bad, "main.log").is_some() {
            return Err(format!("should reject {bad}"));
        }
    }
    let base = std::env::temp_dir().join(format!("kimi-retention-{}", uuid_v4_string()));
    let logs = base.join("logs");
    let incidents = logs.join("incidents");
    let dumps = logs.join("crashDumps").join("stable");
    std::fs::create_dir_all(&incidents).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dumps).map_err(|e| e.to_string())?;
    std::fs::write(logs.join("main.log.0"), b"x").map_err(|e| e.to_string())?;
    std::fs::write(logs.join("main.log.9"), b"x").map_err(|e| e.to_string())?;
    std::fs::write(incidents.join("a.json"), b"{}").map_err(|e| e.to_string())?;
    std::fs::write(dumps.join("a.dmp"), b"x").map_err(|e| e.to_string())?;
    let removed = prune_diagnostic_files(
        1_000_000_000_000,
        &[logs.clone()],
        "main.log",
        "incidents",
        "crashDumps",
    );
    if removed == 0 {
        return Err("nothing pruned".into());
    }
    if logs.join("main.log.9").exists() {
        return Err("surplus rotated log kept".into());
    }
    if !logs.join("main.log.0").exists() {
        return Err("current rotated log removed".into());
    }
    let _ = std::fs::remove_dir_all(&base);
    Ok(())
}

/// `scheduleDiagnosticPruning()`: marks pruning as scheduled once per process.
pub fn schedule_diagnostic_pruning() -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    static SCHEDULED: AtomicBool = AtomicBool::new(false);
    !SCHEDULED.swap(true, Ordering::SeqCst)
}
