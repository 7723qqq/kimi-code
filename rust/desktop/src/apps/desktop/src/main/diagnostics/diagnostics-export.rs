//! Ported from apps/desktop/src/main/diagnostics/diagnostics-export.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::*;


pub fn rotate_backend_stderr_log(path: &std::path::Path) {
    let oversized = std::fs::metadata(path).map(|m| m.len() > 5 * 1024 * 1024).unwrap_or(false);
    if !oversized {
        return;
    }
    for index in (1..5).rev() {
        let from = std::path::PathBuf::from(format!("{}.{index}", path.display()));
        if from.exists() {
            let _ = std::fs::rename(&from, std::path::PathBuf::from(format!("{}.{}", path.display(), index + 1)));
        }
    }
    let _ = std::fs::rename(path, std::path::PathBuf::from(format!("{}.1", path.display())));
}

pub fn backend_web_assets_dir(working_dir: &std::path::Path) -> Option<std::path::PathBuf> {
    for ancestor in working_dir.ancestors() {
        for candidate in [ancestor.join("desktop-dist"), ancestor.join("apps/desktop/desktop-dist")] {
            if candidate.join("index.html").is_file() {
                if let Ok(directory) = std::fs::canonicalize(candidate) {
                    return Some(directory);
                }
            }
        }
    }
    None
}

pub fn diagnostics_zip_crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, entry) in table.iter_mut().enumerate() {
        let mut crc = i as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                0xEDB88320 ^ (crc >> 1)
            } else {
                crc >> 1
            };
        }
        *entry = crc;
    }
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in data {
        crc = table[((crc ^ byte as u32) & 0xFF) as usize] ^ (crc >> 8);
    }
    crc ^ 0xFFFF_FFFF
}

pub fn write_stored_zip(path: &std::path::Path, entries: &[(String, Vec<u8>)]) -> Result<(), String> {
    use std::io::Write as _;
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let (year, month, day) = epoch_to_ymd(secs);
    let tod = secs.rem_euclid(86_400);
    let dos_time = (((tod / 3600) as u32) << 11) | (((tod % 3600 / 60) as u32) << 5) | (((tod % 60) / 2) as u32);
    let dos_date = (((year.max(1980) - 1980) as u32) << 9) | (month << 5) | day;
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    for (name, data) in entries {
        let crc = diagnostics_zip_crc32(data);
        let size = data.len() as u32;
        let offset = out.len() as u32;
        out.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0x0800u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&dos_time.to_le_bytes());
        out.extend_from_slice(&dos_date.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        central.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0x0800u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&dos_time.to_le_bytes());
        central.extend_from_slice(&dos_date.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&(name.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let central_offset = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&central_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    std::fs::File::create(path)
        .and_then(|mut f| f.write_all(&out))
        .map_err(|e| format!("write diagnostics zip: {e}"))
}

pub fn collect_crash_dumps(root: &std::path::Path, depth: i32, now_ms: i64, out: &mut Vec<std::path::PathBuf>) {
    let Ok(read) = std::fs::read_dir(root) else {
        return;
    };
    let mut paths: Vec<std::path::PathBuf> = read.filter_map(|e| e.ok().map(|e| e.path())).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            if depth > 0 {
                collect_crash_dumps(&path, depth - 1, now_ms, out);
            }
        } else if path.extension().map(|e| e == "dmp").unwrap_or(false) {
            let fresh = std::fs::metadata(&path)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| now_ms - d.as_millis() as i64 <= 30 * 86_400_000)
                .unwrap_or(false);
            if fresh {
                out.push(path);
            }
        }
    }
}

pub fn export_diagnostics_zip(
    server_version: &str,
    endpoint_addr: &str,
    locale: &str,
    theme: &str,
    prevent_sleep: &str,
    session_count: usize,
    selected: Option<&str>,
    shortcut_overrides: usize,
) -> Result<std::path::PathBuf, String> {
    let root = kimi_home().join("logs");
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    let exported_log = |name: &str| -> bool {
        let rotated = |prefix: &str| -> bool {
            name.strip_prefix(prefix)
                .map(|suffix| !suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit()))
                .unwrap_or(false)
        };
        name == "kimi-code-desktop.log"
            || rotated("kimi-code-desktop.log.")
            || name == "kimi-code.log"
            || rotated("kimi-code.log.")
            || (name.starts_with("desktop-launch-")
                && name.ends_with(".json")
                && name.len() > 20
                && name[15..name.len() - 5]
                    .chars()
                    .all(|c| c.is_ascii_lowercase()))
    };
    if let Ok(read) = std::fs::read_dir(&root) {
        let mut names: Vec<String> = read
            .filter_map(|e| e.ok().and_then(|e| e.file_name().into_string().ok()))
            .collect();
        names.sort();
        for name in names {
            if exported_log(&name) {
                if let Ok(data) = std::fs::read(root.join(&name)) {
                    entries.push((format!("logs/{name}"), data));
                }
            }
        }
    }
    let incidents_dir = root.join("desktop-incidents");
    if let Ok(read) = std::fs::read_dir(&incidents_dir) {
        let mut names: Vec<String> = read
            .filter_map(|e| e.ok().and_then(|e| e.file_name().into_string().ok()))
            .collect();
        names.sort();
        for name in names {
            if name.ends_with(".json") {
                if let Ok(data) = std::fs::read(incidents_dir.join(&name)) {
                    entries.push((format!("incidents/{name}"), data));
                }
            }
        }
    }
    let crash_root = root.join("desktop-crashes");
    let mut dumps: Vec<std::path::PathBuf> = Vec::new();
    collect_crash_dumps(&crash_root, 3, now_ms, &mut dumps);
    for dump in dumps {
        if let Ok(rel) = dump.strip_prefix(&crash_root) {
            if let Ok(data) = std::fs::read(&dump) {
                entries.push((
                    format!("crashes/{}", rel.to_string_lossy().replace('\\', "/")),
                    data,
                ));
            }
        }
    }
    let secs = now_ms.div_euclid(1000);
    let (year, month, day) = epoch_to_ymd(secs);
    let tod = secs.rem_euclid(86_400);
    let generated_at = format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.000Z",
        tod / 3600,
        (tod % 3600) / 60,
        tod % 60
    );
    let stamp = format!(
        "{year:04}{month:02}{day:02}-{:02}{:02}{:02}",
        tod / 3600,
        (tod % 3600) / 60,
        tod % 60
    );
    let endpoint = if endpoint_addr.is_empty() || endpoint_addr == "-" {
        endpoint_addr.to_string()
    } else if endpoint_addr.starts_with("http://") || endpoint_addr.starts_with("https://") {
        endpoint_addr.to_string()
    } else {
        format!("http://{endpoint_addr}")
    };
    let snapshot = json!({
        "generatedAt": generated_at,
        "app": {
            "version": crate::release::pr_preview_launcher::host_identity().0,
            "channel": crate::diagnostics::log::launch_channel(),
            "locale": locale,
            "serverVersion": server_version,
        },
        "settings": { "theme": theme, "preventSleep": prevent_sleep },
        "endpoint": endpoint,
        "sessions": session_count,
        "selected": selected,
        "shortcutOverrides": shortcut_overrides,
    });
    entries.push((
        "diagnostics.json".to_string(),
        format!("{}\n", serde_json::to_string_pretty(&snapshot).unwrap_or_else(|_| "{}".into())).into_bytes(),
    ));
    let downloads = std::env::var("USERPROFILE")
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var("HOME").ok())
        .map(|home| std::path::PathBuf::from(home).join("Downloads"))
        .unwrap_or_else(|| root.clone());
    std::fs::create_dir_all(&downloads).map_err(|e| format!("create diagnostics dir: {e}"))?;
    let target = downloads.join(format!("kimi-code-diagnostics-{stamp}.zip"));
    write_stored_zip(&target, &entries)?;
    Ok(target)
}

pub const DIAGNOSTICS_FEEDBACK_ARCHIVE_LIMIT_BYTES: usize = 100 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiagnosticsEntry {
    pub source: std::path::PathBuf,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagnosticsArchiveResult {
    pub file_name: String,
    pub bytes: Vec<u8>,
}

pub fn is_runtime_log_name(name: &str) -> bool {
    let is_rotated = |prefix: &str| -> bool {
        name.strip_prefix(prefix)
            .is_some_and(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()))
    };
    name == "kimi-code-desktop.log"
        || is_rotated("kimi-code-desktop.log.")
        || name == "kimi-code.log"
        || is_rotated("kimi-code.log.")
}

pub fn is_launch_state_name(name: &str) -> bool {
    name.starts_with("desktop-launch-")
        && name.ends_with(".json")
        && name.len() > 20
        && name[15..name.len() - 5]
            .chars()
            .all(|c| c.is_ascii_lowercase())
}

pub fn sorted_names(dir: &std::path::Path) -> Vec<String> {
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = read
        .filter_map(|e| e.ok().and_then(|e| e.file_name().into_string().ok()))
        .collect();
    names.sort();
    names
}

pub fn collect_diagnostics_entries(log_dirs: &[std::path::PathBuf], now_ms: i64) -> Vec<DiagnosticsEntry> {
    let mut entries = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut idx = 0usize;
    for dir in log_dirs {
        if !seen.insert(dir.clone()) {
            continue;
        }
        let prefix = if idx == 0 {
            String::new()
        } else {
            format!("extra-{idx}/")
        };
        idx += 1;
        for name in sorted_names(dir) {
            if is_runtime_log_name(&name) || is_launch_state_name(&name) {
                entries.push(DiagnosticsEntry {
                    source: dir.join(&name),
                    name: format!("{prefix}logs/{name}"),
                });
            }
        }
        let incidents = dir.join("desktop-incidents");
        for name in sorted_names(&incidents) {
            if name.ends_with(".json") {
                entries.push(DiagnosticsEntry {
                    source: incidents.join(&name),
                    name: format!("{prefix}incidents/{name}"),
                });
            }
        }
        let crash_root = dir.join("desktop-crashes");
        let mut dumps = Vec::new();
        collect_crash_dumps(&crash_root, 3, now_ms, &mut dumps);
        for dump in dumps {
            if let Ok(rel) = dump.strip_prefix(&crash_root) {
                entries.push(DiagnosticsEntry {
                    source: dump.clone(),
                    name: format!(
                        "{prefix}crashes/{}",
                        rel.to_string_lossy().replace('\\', "/")
                    ),
                });
            }
        }
    }
    entries
}

pub fn write_diagnostics_zip(
    target: &std::path::Path,
    entries: &[DiagnosticsEntry],
    snapshot: &Value,
) -> Result<(usize, u64), String> {
    let mut payload: Vec<(String, Vec<u8>)> = Vec::new();
    let mut files = 0usize;
    for entry in entries {
        if let Ok(data) = std::fs::read(&entry.source) {
            payload.push((entry.name.clone(), data));
            files += 1;
        }
    }
    let snap_bytes = format!(
        "{}\n",
        serde_json::to_string_pretty(snapshot).unwrap_or_else(|_| "{}".into())
    )
    .into_bytes();
    payload.push(("diagnostics.json".to_string(), snap_bytes));
    write_stored_zip(target, &payload)?;
    let bytes = std::fs::metadata(target).map(|m| m.len()).unwrap_or(0);
    Ok((files, bytes))
}

pub fn diagnostics_file_name(now_secs: i64) -> String {
    let (year, month, day) = epoch_to_ymd(now_secs);
    let tod = now_secs.rem_euclid(86_400);
    format!(
        "kimi-code-diagnostics-{year:04}{month:02}{day:02}-{:02}{:02}{:02}.zip",
        tod / 3600,
        (tod % 3600) / 60,
        tod % 60
    )
}

pub fn is_real_file_under(root: &std::path::Path, target: &std::path::Path) -> bool {
    let Ok(rel) = target.strip_prefix(root) else {
        return false;
    };
    if rel.as_os_str().is_empty() || rel.is_absolute() {
        return false;
    }
    let Ok(root_meta) = std::fs::symlink_metadata(root) else {
        return false;
    };
    if !root_meta.file_type().is_dir() {
        return false;
    }
    let mut current = root.to_path_buf();
    let parts: Vec<_> = rel.components().collect();
    for (i, part) in parts.iter().enumerate() {
        if matches!(part, std::path::Component::ParentDir) {
            return false;
        }
        current.push(part);
        let Ok(meta) = std::fs::symlink_metadata(&current) else {
            return false;
        };
        if i + 1 < parts.len() {
            if !meta.file_type().is_dir() {
                return false;
            }
        } else if !meta.file_type().is_file() {
            return false;
        }
    }
    true
}

pub fn copy_feedback_log(source: &std::path::Path, dest: &std::path::Path) -> Result<(), String> {
    let meta = std::fs::symlink_metadata(source).map_err(|e| e.to_string())?;
    if !meta.file_type().is_file() {
        return Err("Not a regular feedback log".to_string());
    }
    std::fs::copy(source, dest)
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub fn collect_feedback_diagnostics_archive() -> Result<DiagnosticsArchiveResult, String> {
    let dir = kimi_home().join("logs");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let file_name = diagnostics_file_name(now);
    let target = std::env::temp_dir().join(&file_name);
    let candidates = collect_diagnostics_entries(&[dir.clone()], now * 1000);
    let entries: Vec<DiagnosticsEntry> = candidates
        .into_iter()
        .filter(|c| is_real_file_under(&dir, &c.source))
        .collect();
    let snapshot = json!({
        "version": crate::release::pr_preview_launcher::host_identity().0,
        "platform": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
    });
    let (_, size) = write_diagnostics_zip(&target, &entries, &snapshot)?;
    if size as usize > DIAGNOSTICS_FEEDBACK_ARCHIVE_LIMIT_BYTES {
        let _ = std::fs::remove_file(&target);
        return Err("Feedback diagnostics archive is too large".to_string());
    }
    let bytes = std::fs::read(&target).map_err(|e| e.to_string());
    let _ = std::fs::remove_file(&target);
    Ok(DiagnosticsArchiveResult {
        file_name,
        bytes: bytes?,
    })
}

pub fn show_message(title: &str, detail: &str) -> String {
    format!("{title}: {detail}")
}

pub fn open_logs_folder() -> Result<std::path::PathBuf, String> {
    let dir = kimi_home().join("logs");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

pub fn build_diagnostics_archive(
    server_version: &str,
    endpoint_addr: &str,
    locale: &str,
    theme: &str,
    prevent_sleep: &str,
    session_count: usize,
    selected: Option<&str>,
    shortcut_overrides: usize,
) -> Result<std::path::PathBuf, String> {
    export_diagnostics_zip(
        server_version,
        endpoint_addr,
        locale,
        theme,
        prevent_sleep,
        session_count,
        selected,
        shortcut_overrides,
    )
}

pub fn report_export(locale: &str, outcome: &Result<std::path::PathBuf, String>) -> String {
    match (locale, outcome) {
        ("zh", Ok(p)) => show_message("诊断信息已导出", &p.to_string_lossy()),
        ("zh", Err(e)) => show_message("诊断信息导出失败", e),
        (_, Ok(p)) => show_message("Diagnostics exported", &p.to_string_lossy()),
        (_, Err(e)) => show_message("Could not export diagnostics", e),
    }
}

pub fn export_diagnostics(
    locale: &str,
    server_version: &str,
    endpoint_addr: &str,
    theme: &str,
    prevent_sleep: &str,
    session_count: usize,
    selected: Option<&str>,
    shortcut_overrides: usize,
) -> String {
    static EXPORT_IN_FLIGHT: AtomicBool = AtomicBool::new(false);
    if EXPORT_IN_FLIGHT.swap(true, Ordering::SeqCst) {
        return String::new();
    }
    let outcome = build_diagnostics_archive(
        server_version,
        endpoint_addr,
        locale,
        theme,
        prevent_sleep,
        session_count,
        selected,
        shortcut_overrides,
    );
    let msg = report_export(locale, &outcome);
    EXPORT_IN_FLIGHT.store(false, Ordering::SeqCst);
    msg
}
