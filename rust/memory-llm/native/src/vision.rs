use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use base64::Engine as _;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::npu::NpuResult;

const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;
const OCR_CACHE_MAX_ENTRIES: usize = 64;
const OCR_CACHE_MAX_BYTES: usize = 16 * 1024 * 1024;
const ALLOWED_IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "gif", "tif", "tiff"];
const BLOCKED_PATH_SEGMENTS: &[&str] = &[".ssh", ".aws", ".gnupg", ".kube", "credentials"];

struct OcrLruCache {
    map: HashMap<String, String>,
    order: VecDeque<String>,
    total_bytes: usize,
    max_entries: usize,
    max_bytes: usize,
}

impl OcrLruCache {
    fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            map: HashMap::new(),
            order: VecDeque::new(),
            total_bytes: 0,
            max_entries,
            max_bytes,
        }
    }

    fn touch(&mut self, key: &str) {
        if let Some(pos) = self.order.iter().position(|k| k == key) {
            self.order.remove(pos);
        }
        self.order.push_back(key.to_string());
    }

    fn get(&mut self, key: &str) -> Option<String> {
        let val = self.map.get(key).cloned()?;
        self.touch(key);
        Some(val)
    }

    fn put(&mut self, key: String, value: String) {
        let sz = value.len();
        if sz > self.max_bytes {
            return;
        }
        if let Some(old) = self.map.remove(&key) {
            self.total_bytes = self.total_bytes.saturating_sub(old.len());
        }
        self.total_bytes = self.total_bytes.saturating_add(sz);
        self.map.insert(key.clone(), value);
        self.touch(&key);
        while self.map.len() > self.max_entries || self.total_bytes > self.max_bytes {
            let Some(evict) = self.order.pop_front() else {
                break;
            };
            if let Some(old) = self.map.remove(&evict) {
                self.total_bytes = self.total_bytes.saturating_sub(old.len());
            }
        }
    }
}

fn ocr_cache() -> &'static Mutex<OcrLruCache> {
    static CACHE: OnceLock<Mutex<OcrLruCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(OcrLruCache::new(OCR_CACHE_MAX_ENTRIES, OCR_CACHE_MAX_BYTES)))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VisionOcrOutput {
    pub sha256: String,
    pub ocr_text: String,
    pub cache_hit: bool,
    pub elapsed_ms: f64,
}

fn strip_data_uri_prefix(s: &str) -> &str {
    if let Some(pos) = s.find(";base64,") {
        &s[pos + 8..]
    } else {
        s
    }
}

fn validate_local_image_path(path: &Path) -> NpuResult<PathBuf> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if !ALLOWED_IMAGE_EXTENSIONS.contains(&ext.as_str()) {
        return Err(format!("unsupported image extension: {ext}").into());
    }
    let canonical = std::fs::canonicalize(path)
        .map_err(|_| format!("imageUrl not found locally: {}", path.display()))?;
    let lower = canonical.to_string_lossy().to_ascii_lowercase();
    for blocked in BLOCKED_PATH_SEGMENTS {
        if lower.contains(blocked) {
            return Err("imageUrl points to a restricted path".into());
        }
    }
    if let Some(name) = canonical.file_name().and_then(|n| n.to_str()) {
        let lower_name = name.to_ascii_lowercase();
        if lower_name.starts_with(".env")
            || lower_name.starts_with("id_rsa")
            || lower_name.starts_with("id_ed25519")
            || lower_name == ".npmrc"
        {
            return Err("imageUrl points to a sensitive file".into());
        }
    }
    let meta = std::fs::metadata(&canonical)?;
    if !meta.is_file() {
        return Err("imageUrl is not a regular file".into());
    }
    if meta.len() > MAX_IMAGE_BYTES {
        return Err(format!("imageUrl exceeds maximum allowed size ({MAX_IMAGE_BYTES} bytes)").into());
    }
    Ok(canonical)
}

fn load_image_bytes(image_base64: Option<&str>, image_url: Option<&str>) -> NpuResult<Vec<u8>> {
    if let Some(b64) = image_base64 {
        let decoded = base64::engine::general_purpose::STANDARD.decode(strip_data_uri_prefix(b64.trim()))?;
        if (decoded.len() as u64) > MAX_IMAGE_BYTES {
            return Err(format!("imageBase64 exceeds maximum allowed size ({MAX_IMAGE_BYTES} bytes)").into());
        }
        return Ok(decoded);
    }
    if let Some(url) = image_url {
        let s = url.trim();
        if s.starts_with("data:") {
            let decoded = base64::engine::general_purpose::STANDARD.decode(strip_data_uri_prefix(s))?;
            if (decoded.len() as u64) > MAX_IMAGE_BYTES {
                return Err(format!("data URI exceeds maximum allowed size ({MAX_IMAGE_BYTES} bytes)").into());
            }
            return Ok(decoded);
        }
        let local_path = if let Some(rest) = s.strip_prefix("file:///") {
            rest.replace('/', "\\")
        } else if let Some(rest) = s.strip_prefix("file://") {
            rest.to_string()
        } else {
            s.to_string()
        };
        let validated = validate_local_image_path(Path::new(&local_path))?;
        return Ok(std::fs::read(validated)?);
    }
    Err("either imageBase64 or imageUrl is required".into())
}

pub fn ocr_image(image_base64: Option<&str>, image_url: Option<&str>) -> NpuResult<VisionOcrOutput> {
    let t0 = Instant::now();
    let bytes = load_image_bytes(image_base64, image_url)?;
    let mut hasher = Sha256::new();
    hasher.update(&bytes);
    let sha256 = hex::encode(hasher.finalize());
    if let Ok(mut cache) = ocr_cache().lock()
        && let Some(cached) = cache.get(&sha256)
    {
        return Ok(VisionOcrOutput {
            sha256,
            ocr_text: cached,
            cache_hit: true,
            elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
        });
    }
    let ocr_text = extract_ocr_text_blocking(&bytes)?;
    if let Ok(mut cache) = ocr_cache().lock() {
        cache.put(sha256.clone(), ocr_text.clone());
    }
    Ok(VisionOcrOutput {
        sha256,
        ocr_text,
        cache_hit: false,
        elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
    })
}

#[cfg(target_os = "windows")]
fn extract_ocr_text_blocking(bytes: &[u8]) -> NpuResult<String> {
    use windows::Graphics::Imaging::BitmapDecoder;
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};

    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(bytes)?;
    let _ = writer.StoreAsync()?.get()?;
    let _ = writer.FlushAsync()?.get()?;
    let _ = writer.DetachStream();
    stream.Seek(0)?;

    let dec = BitmapDecoder::CreateAsync(&stream)?.get()?;
    let bitmap = dec.GetSoftwareBitmapAsync()?.get()?;
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()?;
    let result = engine.RecognizeAsync(&bitmap)?.get()?;
    Ok(result.Text()?.to_string_lossy())
}

#[cfg(not(target_os = "windows"))]
fn extract_ocr_text_blocking(_bytes: &[u8]) -> NpuResult<String> {
    Err("native WinRT OCR is only available on Windows".into())
}

#[cfg(test)]
mod tests {
    use super::{OcrLruCache, validate_local_image_path};
    use std::path::Path;

    #[test]
    fn ocr_lru_evicts_oldest_and_respects_byte_budget() {
        let mut cache = OcrLruCache::new(2, 10);
        cache.put("a".into(), "1234".into());
        cache.put("b".into(), "5678".into());
        assert_eq!(cache.get("a").as_deref(), Some("1234"));
        cache.put("c".into(), "90".into());
        assert_eq!(cache.get("b"), None);
        assert_eq!(cache.get("a").as_deref(), Some("1234"));
        assert_eq!(cache.get("c").as_deref(), Some("90"));
        cache.put("d".into(), "abcdefghi".into());
        assert_eq!(cache.get("a"), None);
        assert_eq!(cache.get("c"), None);
        assert_eq!(cache.get("d").as_deref(), Some("abcdefghi"));
        cache.put("huge".into(), "01234567890".into());
        assert_eq!(cache.get("huge"), None);
    }

    #[test]
    fn rejects_non_image_and_sensitive_paths() {
        assert!(validate_local_image_path(Path::new("notes.txt")).is_err());
        let dir = std::env::temp_dir().join(format!("kimi-native-vpath-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let env_img = dir.join(".env.png");
        std::fs::write(&env_img, b"secret").unwrap();
        assert!(validate_local_image_path(&env_img).is_err());
        let ok_img = dir.join("ok.png");
        std::fs::write(&ok_img, b"png").unwrap();
        assert!(validate_local_image_path(&ok_img).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
