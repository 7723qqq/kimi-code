//! Diagnostics export (apps/desktop/src/main/diagnostics).

fn diagnostics_zip_crc32(data: &[u8]) -> u32 {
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

fn write_stored_zip(path: &std::path::Path, entries: &[(String, Vec<u8>)]) -> Result<(), String> {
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

fn collect_crash_dumps(root: &std::path::Path, depth: i32, now_ms: i64, out: &mut Vec<std::path::PathBuf>) {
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

fn export_diagnostics_zip(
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
            "version": env!("CARGO_PKG_VERSION"),
            "channel": "dev",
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
fn diagnostics_zip_crc32(data: &[u8]) -> u32 {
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

fn write_stored_zip(path: &std::path::Path, entries: &[(String, Vec<u8>)]) -> Result<(), String> {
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

fn collect_crash_dumps(root: &std::path::Path, depth: i32, now_ms: i64, out: &mut Vec<std::path::PathBuf>) {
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

fn export_diagnostics_zip(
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
            "version": env!("CARGO_PKG_VERSION"),
            "channel": "dev",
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
