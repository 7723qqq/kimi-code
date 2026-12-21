//! Port of `apps/desktop/src/main/release/pr-preview-tgz.ts` (191 lines).
//! Full tar.gz extraction with gunzip output limit, PAX/GNU long names,
//! traversal protection, entry/size caps and executable mode preservation.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use flate2::read::GzDecoder;

pub const TS_SOURCE: &str = "apps/desktop/src/main/release/pr-preview-tgz.ts";
pub const TS_LINES: usize = 191;

pub const TS_FUNCTIONS: &[&str] = &["extractNpmTarballToDirectory"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("ExtractTgzOptions", "interface"),
    ("extractNpmTarballToDirectory", "function"),
];

pub const BLOCK_SIZE: usize = 512;
pub const DEFAULT_MAX_EXTRACTED_BYTES: u64 = 300 * 1024 * 1024;
pub const DEFAULT_MAX_ENTRIES: u64 = 8_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExtractTgzOptions {
    pub maxExtractedBytes: Option<u64>,
    pub maxEntries: Option<u64>,
    pub stripTopLevelPackageDir: Option<bool>,
}

fn read_tar_string(block: &[u8], offset: usize, length: usize) -> String {
    let end = (offset + length).min(block.len());
    if offset >= end {
        return String::new();
    }
    let mut nul = offset;
    while nul < end && block[nul] != 0 {
        nul += 1;
    }
    String::from_utf8_lossy(&block[offset..nul]).into_owned()
}

fn read_tar_octal_or_base256(block: &[u8], offset: usize, length: usize) -> Result<f64, String> {
    let first = block.get(offset).copied().unwrap_or(0);
    if (first & 0x80) != 0 {
        let mut value: u128 = 0;
        for index in offset..offset + length {
            let byte = block.get(index).copied().unwrap_or(0) as u128;
            if index == offset {
                value = byte & 0x7f;
            } else {
                value = (value << 8) | byte;
            }
        }
        return Ok(value as f64);
    }
    let raw = read_tar_string(block, offset, length);
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(0.0);
    }
    let mut parsed: u128 = 0;
    let mut any = false;
    for ch in raw.chars() {
        if let Some(digit) = ch.to_digit(8) {
            any = true;
            parsed = parsed.saturating_mul(8).saturating_add(digit as u128);
        } else {
            // JS Number.parseInt stops at the first non-octal character.
            break;
        }
    }
    if !any {
        return Err(format!("Invalid tar numeric field: {raw}"));
    }
    Ok(parsed as f64)
}

fn is_zero_block(block: &[u8]) -> bool {
    block.iter().all(|byte| *byte == 0)
}

fn parse_pax_headers(payload: &[u8]) -> Vec<(String, String)> {
    let text = String::from_utf8_lossy(payload);
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut result: Vec<(String, String)> = Vec::new();
    let mut cursor: usize = 0;
    while cursor < units.len() {
        let Some(relative_space) = units[cursor..].iter().position(|u| *u == b' ' as u16) else {
            break;
        };
        let space_idx = cursor + relative_space;
        let length_text = String::from_utf16_lossy(&units[cursor..space_idx]);
        let record_length = length_text.trim().parse::<i64>().ok();
        let Some(record_length) = record_length else {
            break;
        };
        let Some(record_length) = (record_length > (space_idx - cursor) as i64)
            .then_some(record_length as usize)
        else {
            break;
        };
        let end = cursor.saturating_add(record_length).min(units.len());
        let start = (space_idx + 1).min(end);
        let mut record_units = units[start..end].to_vec();
        if record_units.last() == Some(&(b'\n' as u16)) {
            record_units.pop();
        }
        let body = String::from_utf16_lossy(&record_units);
        if let Some(eq_idx) = body.find('=') {
            if eq_idx > 0 {
                let key = body[..eq_idx].to_string();
                let value = body[eq_idx + 1..].to_string();
                if let Some(existing) = result.iter_mut().find(|(k, _)| *k == key) {
                    existing.1 = value;
                } else {
                    result.push((key, value));
                }
            }
        }
        cursor = cursor.saturating_add(record_length);
    }
    result
}

fn normalize_archive_path(raw_path: &str, strip_package_prefix: bool) -> Result<Option<String>, String> {
    if raw_path.contains('\0') || raw_path.contains('\\') {
        return Err(format!("Unsafe tar entry path: {raw_path}"));
    }
    let mut trimmed = raw_path;
    while trimmed.starts_with("./") {
        trimmed = &trimmed[2..];
        while trimmed.starts_with('/') {
            trimmed = &trimmed[1..];
        }
    }
    if trimmed.is_empty() {
        return Ok(None);
    }
    let bytes = trimmed.as_bytes();
    let absolute = trimmed.starts_with('/')
        || (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':');
    if absolute {
        return Err(format!("Absolute tar entry path rejected: {raw_path}"));
    }
    let mut segments: Vec<&str> = trimmed
        .split('/')
        .filter(|segment| !segment.is_empty() && *segment != ".")
        .collect();
    if segments.iter().any(|segment| *segment == "..") {
        return Err(format!("Path traversal tar entry rejected: {raw_path}"));
    }
    if segments.is_empty() {
        return Ok(None);
    }
    if strip_package_prefix && segments[0] == "package" {
        segments.remove(0);
    }
    if segments.is_empty() {
        return Ok(None);
    }
    Ok(Some(segments.join("/")))
}

fn lexical_normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push(component.as_os_str());
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

fn resolve_inside_root(root_dir: &str, normalized_rel_path: &str) -> Result<PathBuf, String> {
    let root_path = Path::new(root_dir);
    let root_resolved = lexical_normalize(root_path);
    let mut full = root_resolved.clone();
    for segment in normalized_rel_path.split('/') {
        full.push(segment);
    }
    let full = lexical_normalize(&full);
    if full != root_resolved && !full.starts_with(&root_resolved) {
        return Err(format!(
            "Tar entry escapes destination root: {normalized_rel_path}"
        ));
    }
    Ok(full)
}

fn gunzip_with_limit(tgz_buffer: &[u8], max_output: u64) -> Result<Vec<u8>, String> {
    let mut decoder = GzDecoder::new(tgz_buffer);
    let mut output = Vec::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = decoder.read(&mut buffer).map_err(|error| error.to_string())?;
        if read == 0 {
            break;
        }
        if output.len() as u64 + read as u64 > max_output {
            return Err(format!(
                "Tar archive exceeds maximum extracted size ({max_output} bytes)"
            ));
        }
        output.extend_from_slice(&buffer[..read]);
    }
    Ok(output)
}

pub fn extractNpmTarballToDirectory(
    tgz_buffer: &[u8],
    destination_dir: &str,
    options: &ExtractTgzOptions,
) -> Result<(), String> {
    let max_extracted_bytes = options.maxExtractedBytes.unwrap_or(DEFAULT_MAX_EXTRACTED_BYTES);
    let max_entries = options.maxEntries.unwrap_or(DEFAULT_MAX_ENTRIES);
    let strip_package_prefix = options.stripTopLevelPackageDir != Some(false);

    let tar_buffer = gunzip_with_limit(tgz_buffer, max_extracted_bytes)?;
    fs::create_dir_all(destination_dir).map_err(|error| error.to_string())?;

    let mut offset: usize = 0;
    let mut total_written: u64 = 0;
    let mut entry_count: u64 = 0;
    let mut pax_headers: Vec<(String, String)> = Vec::new();
    let mut gnu_long_path: Option<String> = None;

    while offset + BLOCK_SIZE <= tar_buffer.len() {
        let header = &tar_buffer[offset..offset + BLOCK_SIZE];
        offset += BLOCK_SIZE;
        if is_zero_block(header) {
            continue;
        }

        let header_size = read_tar_octal_or_base256(header, 124, 12)?;
        let mode = read_tar_octal_or_base256(header, 100, 8)?;
        let type_byte = header.get(156).copied().unwrap_or(0);
        let type_flag = if type_byte == 0 { '0' } else { char::from_u32(type_byte as u32).unwrap_or('\0') };
        let pax_size_raw = if type_flag != 'x' && type_flag != 'g' && type_flag != 'L' {
            pax_headers
                .iter()
                .find(|(key, _)| key == "size")
                .map(|(_, value)| value.clone())
        } else {
            None
        };
        let pax_size = pax_size_raw.and_then(|raw| {
            if raw.is_empty() || !raw.chars().all(|ch| ch.is_ascii_digit()) {
                return None;
            }
            raw.parse::<u64>().ok().filter(|value| *value <= 9_007_199_254_740_991)
        });
        let size = pax_size.map(|value| value as f64).unwrap_or(header_size);
        if !size.is_finite() || size < 0.0 || (offset as f64) + size > tar_buffer.len() as f64 {
            return Err("Truncated tar archive".to_string());
        }
        let size_usize = size as usize;
        let payload = &tar_buffer[offset..offset + size_usize];
        let padded_size = ((size_usize + BLOCK_SIZE - 1) / BLOCK_SIZE) * BLOCK_SIZE;
        offset = offset.saturating_add(padded_size);

        if type_flag == 'g' {
            continue;
        }
        if type_flag == 'x' {
            pax_headers = parse_pax_headers(payload);
            continue;
        }
        if type_flag == 'L' {
            gnu_long_path = Some(read_tar_string(payload, 0, payload.len()));
            continue;
        }

        let name = read_tar_string(header, 0, 100);
        let prefix = read_tar_string(header, 345, 155);
        let pax_path = pax_headers
            .iter()
            .find(|(key, _)| key == "path")
            .map(|(_, value)| value.clone());
        let raw_path = pax_path
            .or_else(|| gnu_long_path.clone())
            .unwrap_or_else(|| if prefix.is_empty() { name } else { format!("{prefix}/{name}") });

        pax_headers.clear();
        gnu_long_path = None;

        entry_count += 1;
        if entry_count > max_entries {
            return Err(format!(
                "Tar archive exceeds maximum entry count ({max_entries})"
            ));
        }

        if type_flag != '0' && type_flag != '5' {
            return Err(format!(
                "Unsupported tar entry type '{type_flag}' for {raw_path}"
            ));
        }

        let Some(rel_path) = normalize_archive_path(&raw_path, strip_package_prefix)? else {
            continue;
        };
        let target_path = resolve_inside_root(destination_dir, &rel_path)?;

        if type_flag == '5' {
            fs::create_dir_all(&target_path).map_err(|error| error.to_string())?;
            continue;
        }

        total_written += payload.len() as u64;
        if total_written > max_extracted_bytes {
            return Err(format!(
                "Tar archive exceeds maximum extracted size ({max_extracted_bytes} bytes)"
            ));
        }

        if let Some(parent) = target_path.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        fs::write(&target_path, payload).map_err(|error| error.to_string())?;
        #[cfg(not(windows))]
        {
            if mode as u64 & 0o111 != 0 {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(&target_path, fs::Permissions::from_mode(0o755));
            }
        }
    }
    Ok(())
}

pub fn extract_npm_tarball_to_directory(
    tgz_buffer: &[u8],
    destination_dir: &str,
    options: &ExtractTgzOptions,
) -> Result<(), String> {
    extractNpmTarballToDirectory(tgz_buffer, destination_dir, options)
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn temp_dir(label: &str) -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "kimi-tgz-{label}-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn header(name: &str, size: usize, type_flag: u8, mode: u32) -> [u8; 512] {
        let mut block = [0u8; 512];
        let name_bytes = name.as_bytes();
        block[..name_bytes.len()].copy_from_slice(name_bytes);
        let mode_text = format!("{:07o}\0", mode);
        block[100..108].copy_from_slice(mode_text.as_bytes());
        let size_text = format!("{:011o}\0", size);
        block[124..136].copy_from_slice(size_text.as_bytes());
        block[156] = type_flag;
        block
    }

    fn push_entry(tar: &mut Vec<u8>, name: &str, content: &[u8], type_flag: u8, mode: u32) {
        tar.extend_from_slice(&header(name, content.len(), type_flag, mode));
        tar.extend_from_slice(content);
        let pad = (512 - content.len() % 512) % 512;
        tar.extend(std::iter::repeat(0u8).take(pad));
    }

    fn gzip(data: &[u8]) -> Vec<u8> {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(data).unwrap();
        encoder.finish().unwrap()
    }

    #[core::prelude::v1::test]
    fn extracts_regular_entries_and_directories_with_package_strip() {
        let mut tar = Vec::new();
        push_entry(&mut tar, "package/", &[], b'5', 0o755);
        push_entry(&mut tar, "package/dist/index.js", b"console.log(1)", b'0', 0o755);
        push_entry(&mut tar, "package/bin/keep.txt", b"ok", b'0', 0o644);
        tar.extend_from_slice(&[0u8; 1024]);
        let dest = temp_dir("normal");
        extractNpmTarballToDirectory(&gzip(&tar), dest.to_str().unwrap(), &ExtractTgzOptions::default()).unwrap();
        assert_eq!(fs::read_to_string(dest.join("dist/index.js")).unwrap(), "console.log(1)");
        assert_eq!(fs::read_to_string(dest.join("bin/keep.txt")).unwrap(), "ok");
        let _ = fs::remove_dir_all(dest);
    }

    #[core::prelude::v1::test]
    fn pax_and_gnu_long_paths_are_applied_and_reset() {
        let long = "package/".to_string() + &"a/".repeat(60) + "file.txt";
        let mut pax_payload = Vec::new();
        let body = format!("path={long}\n");
        let len = body.len() + 4;
        pax_payload.extend_from_slice(format!("{len} ").as_bytes());
        pax_payload.extend_from_slice(body.as_bytes());
        let mut tar = Vec::new();
        push_entry(&mut tar, "PaxHeader", &pax_payload, b'x', 0o644);
        push_entry(&mut tar, "ignored", b"pax", b'0', 0o644);
        // GNU long name for explicit size and following entry.
        let mut gnu = Vec::new();
        gnu.extend_from_slice(b"package/gnu/name.txt\0");
        push_entry(&mut tar, "././@LongLink", &gnu, b'L', 0o644);
        push_entry(&mut tar, "short", b"long", b'0', 0o644);
        let dest = temp_dir("long");
        extractNpmTarballToDirectory(&gzip(&tar), dest.to_str().unwrap(), &ExtractTgzOptions::default()).unwrap();
        assert_eq!(fs::read_to_string(dest.join(&long["package/".len()..])).unwrap(), "pax");
        assert_eq!(fs::read_to_string(dest.join("gnu/name.txt")).unwrap(), "long");
        let _ = fs::remove_dir_all(dest);
    }

    #[core::prelude::v1::test]
    fn rejects_traversal_absolute_unsupported_and_limits() {
        let dest = temp_dir("reject");
        let dest_str = dest.to_str().unwrap().to_string();
        let mut tar = Vec::new();
        push_entry(&mut tar, "package/../evil.txt", b"x", b'0', 0o644);
        let err = extractNpmTarballToDirectory(&gzip(&tar), &dest_str, &ExtractTgzOptions::default()).unwrap_err();
        assert!(err.contains("Path traversal tar entry rejected"), "{err}");

        let mut tar = Vec::new();
        push_entry(&mut tar, "/etc/passwd", b"x", b'0', 0o644);
        let err = extractNpmTarballToDirectory(&gzip(&tar), &dest_str, &ExtractTgzOptions::default()).unwrap_err();
        assert!(err.contains("Absolute tar entry path rejected"), "{err}");

        let mut tar = Vec::new();
        push_entry(&mut tar, "C:/x", b"x", b'0', 0o644);
        let err = extractNpmTarballToDirectory(&gzip(&tar), &dest_str, &ExtractTgzOptions::default()).unwrap_err();
        assert!(err.contains("Absolute tar entry path rejected"), "{err}");

        let mut tar = Vec::new();
        push_entry(&mut tar, "package/link", b"target", b'2', 0o777);
        let err = extractNpmTarballToDirectory(&gzip(&tar), &dest_str, &ExtractTgzOptions::default()).unwrap_err();
        assert!(err.contains("Unsupported tar entry type '2' for package/link"), "{err}");

        let mut tar = Vec::new();
        push_entry(&mut tar, "package/a.txt", b"abc", b'0', 0o644);
        push_entry(&mut tar, "package/b.txt", b"def", b'0', 0o644);
        let err = extractNpmTarballToDirectory(
            &gzip(&tar),
            &dest_str,
            &ExtractTgzOptions { maxEntries: Some(1), maxExtractedBytes: None, stripTopLevelPackageDir: None },
        )
        .unwrap_err();
        assert_eq!(err, "Tar archive exceeds maximum entry count (1)");

        let mut tar = Vec::new();
        push_entry(&mut tar, "package/a.txt", b"abcdef", b'0', 0o644);
        let err = extractNpmTarballToDirectory(
            &gzip(&tar),
            &dest_str,
            &ExtractTgzOptions { maxEntries: None, maxExtractedBytes: Some(5), stripTopLevelPackageDir: None },
        )
        .unwrap_err();
        assert_eq!(err, "Tar archive exceeds maximum extracted size (5 bytes)");

        let mut tar = header("package/a.txt", 100, b'0', 0o644).to_vec();
        tar.extend_from_slice(&[0u8; 10]);
        let err = extractNpmTarballToDirectory(&gzip(&tar), &dest_str, &ExtractTgzOptions::default()).unwrap_err();
        assert_eq!(err, "Truncated tar archive");

        let _ = fs::remove_dir_all(dest);
    }

    #[core::prelude::v1::test]
    fn supports_base256_size_and_rejects_unsafe_paths() {
        let mut block = header("package/blob.bin", 0, b'0', 0o644);
        block[124..136].fill(0);
        block[124] = 0x80;
        block[135] = 3;
        let mut tar = block.to_vec();
        tar.extend_from_slice(b"xyz");
        tar.extend_from_slice(&[0u8; 509]);
        let dest = temp_dir("base256");
        extractNpmTarballToDirectory(&gzip(&tar), dest.to_str().unwrap(), &ExtractTgzOptions::default()).unwrap();
        assert_eq!(fs::read(dest.join("blob.bin")).unwrap(), b"xyz");

        for (raw, expected) in [
            ("package/a\\b", "Unsafe tar entry path"),
            ("package/\0bad", "Unsafe tar entry path"),
            ("./", "EMPTY"),
        ] {
            if expected == "EMPTY" {
                assert_eq!(normalize_archive_path(raw, true).unwrap(), None);
            } else {
                assert!(normalize_archive_path(raw, true).unwrap_err().contains(expected));
            }
        }
        assert_eq!(normalize_archive_path("././package/x/y", true).unwrap().as_deref(), Some("x/y"));
        assert_eq!(normalize_archive_path("package", true).unwrap(), None);
        assert_eq!(normalize_archive_path("other/./a//b", true).unwrap().as_deref(), Some("other/a/b"));
        let _ = fs::remove_dir_all(dest);
    }
}
