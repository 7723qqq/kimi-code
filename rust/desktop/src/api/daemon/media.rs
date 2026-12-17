//! Media decode -> cache (renderer/lib/mediaPreview.ts, videoThumbnail.ts).

fn persistable_browser_favicon(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    if text.starts_with("data:image/") && text.chars().count() <= 16 * 1024 {
        return Some(text.to_string());
    }
    let candidate = bounded_browser_string(value, 2048)?;
    let lower = candidate.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        Some(candidate)
    } else {
        None
    }
}

fn decode_image_to_cache(b64: &str, source_path: &str) -> Option<std::path::PathBuf> {
    let bytes = b64_decode(b64)?;
    if bytes.is_empty() {
        return None;
    }
    let ext = std::path::Path::new(source_path)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .filter(|e| ["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "avif", "ico"].contains(&e.as_str()))
        .unwrap_or_else(|| "png".to_string());
    let dir = kimi_home().join("media-cache");
    std::fs::create_dir_all(&dir).ok()?;
    fn fnv1a(seed: u64, data: &[u8]) -> u64 {
        let mut h = seed;
        for &b in data {
            h ^= b as u64;
            h = h.wrapping_mul(0x100_0000_01b3);
        }
        h
    }
    let name = format!(
        "preview-{:016x}{:016x}.{ext}",
        fnv1a(0xcbf2_9ce4_8422_2325, &bytes),
        fnv1a(0x8422_2325_cbf2_9ce4, b64.as_bytes())
    );
    let dest = dir.join(&name);
    if !dest.exists() {
        let tmp = dir.join(format!("{name}.{}.tmp", std::process::id()));
        std::fs::write(&tmp, &bytes).ok()?;
        if std::fs::rename(&tmp, &dest).is_err() {
            let _ = std::fs::remove_file(&tmp);
            if !dest.exists() {
                return None;
            }
        }
        prune_media_cache(&dir, 200);
    }
    Some(dest)
}

fn prune_media_cache(dir: &Path, keep: usize) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if !name.starts_with("preview-") {
            continue;
        }
        let modified = entry.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
        entries.push((modified, path));
    }
    if entries.len() <= keep {
        return;
    }
    entries.sort_by_key(|(modified, _)| *modified);
    for (_, path) in entries.iter().take(entries.len() - keep) {
        let _ = std::fs::remove_file(path);
    }
}
fn persistable_browser_favicon(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    if text.starts_with("data:image/") && text.chars().count() <= 16 * 1024 {
        return Some(text.to_string());
    }
    let candidate = bounded_browser_string(value, 2048)?;
    let lower = candidate.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        Some(candidate)
    } else {
        None
    }
}

fn decode_image_to_cache(b64: &str, source_path: &str) -> Option<std::path::PathBuf> {
    let bytes = b64_decode(b64)?;
    if bytes.is_empty() {
        return None;
    }
    let ext = std::path::Path::new(source_path)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .filter(|e| ["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "avif", "ico"].contains(&e.as_str()))
        .unwrap_or_else(|| "png".to_string());
    let dir = kimi_home().join("media-cache");
    std::fs::create_dir_all(&dir).ok()?;
    fn fnv1a(seed: u64, data: &[u8]) -> u64 {
        let mut h = seed;
        for &b in data {
            h ^= b as u64;
            h = h.wrapping_mul(0x100_0000_01b3);
        }
        h
    }
    let name = format!(
        "preview-{:016x}{:016x}.{ext}",
        fnv1a(0xcbf2_9ce4_8422_2325, &bytes),
        fnv1a(0x8422_2325_cbf2_9ce4, b64.as_bytes())
    );
    let dest = dir.join(&name);
    if !dest.exists() {
        let tmp = dir.join(format!("{name}.{}.tmp", std::process::id()));
        std::fs::write(&tmp, &bytes).ok()?;
        if std::fs::rename(&tmp, &dest).is_err() {
            let _ = std::fs::remove_file(&tmp);
            if !dest.exists() {
                return None;
            }
        }
        prune_media_cache(&dir, 200);
    }
    Some(dest)
}

fn prune_media_cache(dir: &Path, keep: usize) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if !name.starts_with("preview-") {
            continue;
        }
        let modified = entry.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
        entries.push((modified, path));
    }
    if entries.len() <= keep {
        return;
    }
    entries.sort_by_key(|(modified, _)| *modified);
    for (_, path) in entries.iter().take(entries.len() - keep) {
        let _ = std::fs::remove_file(path);
    }
}
