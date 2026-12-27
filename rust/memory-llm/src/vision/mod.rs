use crate::types::EngineError;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};
use tokio::sync::Mutex;

pub const DEFAULT_VISION_CACHE_MAX_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisionDigestRequest {
    #[serde(default)]
    pub image_base64: Option<String>,
    #[serde(default)]
    pub image_url: Option<String>,
    #[serde(default)]
    pub media_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisionDigestBody {
    pub error_text: String,
    pub ui_elements: Vec<String>,
    pub status: String,
    pub paths: Vec<String>,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VisionDigestResponse {
    pub sha256: String,
    pub cache_hit: bool,
    pub ocr_text: String,
    pub digest: VisionDigestBody,
    pub elapsed_ms: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CachedVisionEntry {
    sha256: String,
    ocr_text: String,
    digest: VisionDigestBody,
}

pub struct VisionCache {
    dir: PathBuf,
    max_bytes: u64,
    lock: Mutex<()>,
}

impl VisionCache {
    pub fn new(dir: PathBuf, max_bytes: u64) -> Self {
        Self {
            dir,
            max_bytes,
            lock: Mutex::new(()),
        }
    }

    fn entry_path(&self, sha256_hex: &str) -> PathBuf {
        self.dir.join(format!("{sha256_hex}.json"))
    }

    pub async fn get(&self, sha256_hex: &str) -> Option<(String, VisionDigestBody)> {
        let _g = self.lock.lock().await;
        let path = self.entry_path(sha256_hex);
        let raw = tokio::fs::read_to_string(&path).await.ok()?;
        let entry: CachedVisionEntry = serde_json::from_str(&raw).ok()?;
        let _ = touch_file_mtime(&path);
        Some((entry.ocr_text, entry.digest))
    }

    pub async fn put(
        &self,
        sha256_hex: &str,
        ocr_text: &str,
        digest: &VisionDigestBody,
    ) -> Result<(), EngineError> {
        let _g = self.lock.lock().await;
        tokio::fs::create_dir_all(&self.dir).await?;
        let entry = CachedVisionEntry {
            sha256: sha256_hex.to_string(),
            ocr_text: ocr_text.to_string(),
            digest: digest.clone(),
        };
        let bytes = serde_json::to_vec(&entry)?;
        let path = self.entry_path(sha256_hex);
        let tmp = self.dir.join(format!("{sha256_hex}.tmp"));
        tokio::fs::write(&tmp, &bytes).await?;
        tokio::fs::rename(&tmp, &path).await?;
        self.evict_lru_locked().await;
        Ok(())
    }

    async fn evict_lru_locked(&self) {
        let Ok(mut rd) = tokio::fs::read_dir(&self.dir).await else {
            return;
        };
        let mut entries: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
        let mut total: u64 = 0;
        while let Ok(Some(item)) = rd.next_entry().await {
            let p = item.path();
            if p.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            if let Ok(meta) = item.metadata().await {
                let sz = meta.len();
                let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
                total = total.saturating_add(sz);
                entries.push((p, sz, mtime));
            }
        }
        if total <= self.max_bytes {
            return;
        }
        entries.sort_by_key(|(_, _, mt)| *mt);
        for (path, sz, _) in entries {
            if total <= self.max_bytes {
                break;
            }
            if tokio::fs::remove_file(&path).await.is_ok() {
                total = total.saturating_sub(sz);
            }
        }
    }
}

fn touch_file_mtime(path: &Path) -> std::io::Result<()> {
    let f = std::fs::OpenOptions::new().write(true).open(path)?;
    let _ = f.set_modified(SystemTime::now());
    Ok(())
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

const MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;
const ALLOWED_IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "gif", "tif", "tiff"];
const BLOCKED_PATH_SEGMENTS: &[&str] = &[".ssh", ".aws", ".gnupg", ".kube", "credentials"];

fn validate_local_image_path(path: &Path) -> Result<PathBuf, EngineError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if !ALLOWED_IMAGE_EXTENSIONS.contains(&ext.as_str()) {
        return Err(EngineError::InvalidRequest(format!(
            "unsupported image extension: {ext}"
        )));
    }
    let canonical = std::fs::canonicalize(path).map_err(|_| {
        EngineError::InvalidRequest(format!("imageUrl not found locally: {}", path.display()))
    })?;
    let lower = canonical.to_string_lossy().to_ascii_lowercase();
    for blocked in BLOCKED_PATH_SEGMENTS {
        if lower.contains(blocked) {
            return Err(EngineError::InvalidRequest(
                "imageUrl points to a restricted path".into(),
            ));
        }
    }
    if let Some(name) = canonical.file_name().and_then(|n| n.to_str()) {
        let lower_name = name.to_ascii_lowercase();
        if lower_name.starts_with(".env")
            || lower_name.starts_with("id_rsa")
            || lower_name.starts_with("id_ed25519")
            || lower_name == ".npmrc"
        {
            return Err(EngineError::InvalidRequest(
                "imageUrl points to a sensitive file".into(),
            ));
        }
    }
    let meta = std::fs::metadata(&canonical).map_err(EngineError::Io)?;
    if !meta.is_file() {
        return Err(EngineError::InvalidRequest("imageUrl is not a regular file".into()));
    }
    if meta.len() > MAX_IMAGE_BYTES {
        return Err(EngineError::InvalidRequest(format!(
            "imageUrl exceeds maximum allowed size ({MAX_IMAGE_BYTES} bytes)"
        )));
    }
    Ok(canonical)
}

pub async fn load_image_bytes(req: &VisionDigestRequest) -> Result<Vec<u8>, EngineError> {
    if let Some(b64) = &req.image_base64 {
        let trimmed = strip_data_uri_prefix(b64.trim());
        let decoded = base64::engine::general_purpose::STANDARD
            .decode(trimmed)
            .map_err(|e| EngineError::InvalidRequest(format!("invalid imageBase64: {e}")))?;
        if (decoded.len() as u64) > MAX_IMAGE_BYTES {
            return Err(EngineError::InvalidRequest(format!(
                "imageBase64 exceeds maximum allowed size ({MAX_IMAGE_BYTES} bytes)"
            )));
        }
        return Ok(decoded);
    }
    if let Some(url) = &req.image_url {
        let s = url.trim();
        if s.starts_with("data:") {
            let payload = strip_data_uri_prefix(s);
            let decoded = base64::engine::general_purpose::STANDARD
                .decode(payload)
                .map_err(|e| EngineError::InvalidRequest(format!("invalid data URI: {e}")))?;
            if (decoded.len() as u64) > MAX_IMAGE_BYTES {
                return Err(EngineError::InvalidRequest(format!(
                    "data URI exceeds maximum allowed size ({MAX_IMAGE_BYTES} bytes)"
                )));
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
        return tokio::fs::read(&validated).await.map_err(EngineError::Io);
    }
    Err(EngineError::InvalidRequest(
        "either imageBase64 or imageUrl is required".into(),
    ))
}

fn strip_data_uri_prefix(s: &str) -> &str {
    if let Some(pos) = s.find(";base64,") {
        &s[pos + 8..]
    } else {
        s
    }
}

pub async fn extract_ocr_text(bytes: Vec<u8>) -> Result<String, EngineError> {
    tokio::task::spawn_blocking(move || extract_ocr_text_blocking(&bytes))
        .await
        .map_err(|e| EngineError::Upstream(format!("ocr task join failed: {e}")))?
}

#[cfg(target_os = "windows")]
fn extract_ocr_text_blocking(bytes: &[u8]) -> Result<String, EngineError> {
    use windows::Graphics::Imaging::BitmapDecoder;
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};

    let stream = InMemoryRandomAccessStream::new()
        .map_err(|e| EngineError::Upstream(format!("WinRT stream failed: {e}")))?;
    let writer = DataWriter::CreateDataWriter(&stream)
        .map_err(|e| EngineError::Upstream(format!("WinRT writer failed: {e}")))?;
    writer
        .WriteBytes(bytes)
        .map_err(|e| EngineError::Upstream(format!("WinRT WriteBytes failed: {e}")))?;
    let store_op = writer
        .StoreAsync()
        .map_err(|e| EngineError::Upstream(format!("WinRT StoreAsync failed: {e}")))?;
    let _ = store_op
        .get()
        .map_err(|e| EngineError::Upstream(format!("WinRT store join failed: {e}")))?;
    let flush_op = writer
        .FlushAsync()
        .map_err(|e| EngineError::Upstream(format!("WinRT FlushAsync failed: {e}")))?;
    let _ = flush_op
        .get()
        .map_err(|e| EngineError::Upstream(format!("WinRT flush join failed: {e}")))?;
    let _ = writer.DetachStream();
    stream
        .Seek(0)
        .map_err(|e| EngineError::Upstream(format!("WinRT Seek failed: {e}")))?;

    let dec = BitmapDecoder::CreateAsync(&stream)
        .map_err(|e| EngineError::Upstream(format!("BitmapDecoder::CreateAsync failed: {e}")))?
        .get()
        .map_err(|e| EngineError::Upstream(format!("BitmapDecoder join failed: {e}")))?;
    let bitmap = dec
        .GetSoftwareBitmapAsync()
        .map_err(|e| EngineError::Upstream(format!("GetSoftwareBitmapAsync failed: {e}")))?
        .get()
        .map_err(|e| EngineError::Upstream(format!("SoftwareBitmap join failed: {e}")))?;
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()
        .map_err(|e| EngineError::Upstream(format!("OcrEngine init failed: {e}")))?;
    let result = engine
        .RecognizeAsync(&bitmap)
        .map_err(|e| EngineError::Upstream(format!("OcrEngine::RecognizeAsync failed: {e}")))?
        .get()
        .map_err(|e| EngineError::Upstream(format!("OCR join failed: {e}")))?;
    let text = result
        .Text()
        .map_err(|e| EngineError::Upstream(format!("OCR Text() failed: {e}")))?
        .to_string_lossy();
    Ok(text)
}

#[cfg(not(target_os = "windows"))]
fn extract_ocr_text_blocking(_bytes: &[u8]) -> Result<String, EngineError> {
    Err(EngineError::Upstream(
        "native WinRT OCR is only available on Windows; configure an external ort vision EP".into(),
    ))
}

pub fn elapsed_ms(t0: Instant) -> f64 {
    t0.elapsed().as_secs_f64() * 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn sha256_cache_hits_and_evicts_lru() {
        let dir = std::env::temp_dir().join(format!("memory-llm-vcache-{}", std::process::id()));
        let _ = tokio::fs::remove_dir_all(&dir).await;
        let cache = VisionCache::new(dir.clone(), 280);
        let d = VisionDigestBody {
            error_text: "SQLITE_BUSY".into(),
            ui_elements: vec!["Retry".into()],
            status: "error".into(),
            paths: vec!["src/a.ts:1".into()],
            summary: "db locked".into(),
        };
        let k1 = sha256_hex(b"img-1");
        let k2 = sha256_hex(b"img-2");
        cache.put(&k1, "ocr1", &d).await.unwrap();
        assert!(cache.get(&k1).await.is_some());
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        cache.put(&k2, "ocr2", &d).await.unwrap();
        assert!(cache.get(&k1).await.is_none());
        assert!(cache.get(&k2).await.is_some());
        let _ = tokio::fs::remove_dir_all(&dir).await;
    }

    #[test]
    fn rejects_non_image_and_sensitive_local_paths() {
        assert!(validate_local_image_path(Path::new("notes.txt")).is_err());
        let dir = std::env::temp_dir().join(format!("memory-llm-vpath-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let env_img = dir.join(".env.png");
        std::fs::write(&env_img, b"secret").unwrap();
        assert!(validate_local_image_path(&env_img).is_err());
        let valid_img = dir.join("screen.png");
        std::fs::write(&valid_img, b"png").unwrap();
        assert!(validate_local_image_path(&valid_img).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
