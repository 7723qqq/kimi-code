//! Port of packages/app-markdown/src/lib/historyImages.ts.

use std::collections::{HashMap, VecDeque};

const MAX_BYTES: usize = 32 * 1024 * 1024;
const MAX_IMAGES: usize = 128;

struct ImageEntry {
    text: String,
    images: HashMap<String, String>,
    bytes: usize,
}

pub struct HistoryImageCache {
    entries: HashMap<String, ImageEntry>,
    order: VecDeque<String>,
    bytes: usize,
    count: usize,
}

impl Default for HistoryImageCache {
    fn default() -> Self {
        Self::new()
    }
}

fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

impl HistoryImageCache {
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            bytes: 0,
            count: 0,
        }
    }

    fn remove(&mut self, key: &str) {
        let Some(entry) = self.entries.remove(key) else {
            return;
        };
        self.bytes -= entry.bytes;
        self.count -= entry.images.len();
        if let Some(position) = self.order.iter().position(|item| item == key) {
            self.order.remove(position);
        }
    }

    pub fn get(&mut self, key: &str, text: &str) -> Option<HashMap<String, String>> {
        let entry = self.entries.get(key)?;
        if entry.text != text {
            self.remove(key);
            return None;
        }
        let images = entry.images.clone();
        if let Some(position) = self.order.iter().position(|item| item == key) {
            self.order.remove(position);
        }
        self.order.push_back(key.to_string());
        Some(images)
    }

    pub fn set(&mut self, key: &str, text: &str, resolved: &[(String, String)]) {
        self.remove(key);
        let mut images = HashMap::new();
        let mut content_len = 0usize;
        for (src, url) in resolved {
            if url.is_empty() || url == src || url.starts_with("blob:") {
                continue;
            }
            content_len += utf16_len(src) + utf16_len(url);
            images.insert(src.clone(), url.clone());
        }
        let size = 2 * (utf16_len(text) + content_len);
        if images.is_empty() || images.len() > MAX_IMAGES || size > MAX_BYTES {
            return;
        }
        let image_count = images.len();
        self.entries.insert(
            key.to_string(),
            ImageEntry {
                text: text.to_string(),
                images,
                bytes: size,
            },
        );
        self.order.push_back(key.to_string());
        self.bytes += size;
        self.count += image_count;
        while self.bytes > MAX_BYTES || self.count > MAX_IMAGES {
            let Some(oldest) = self.order.front().cloned() else {
                break;
            };
            self.remove(&oldest);
        }
    }
}

pub fn create_history_image_cache() -> HistoryImageCache {
    HistoryImageCache::new()
}

#[cfg(test)]
mod tests {
    use super::HistoryImageCache;

    #[core::prelude::v1::test]
    fn caches_matching_text_and_filters_unusable_urls() {
        let mut cache = HistoryImageCache::new();
        cache.set(
            "turn1",
            "hello",
            &[
                ("a.png".to_string(), "file://a.png".to_string()),
                ("b.png".to_string(), "b.png".to_string()),
                ("c.png".to_string(), "blob:x".to_string()),
                ("d.png".to_string(), "".to_string()),
            ],
        );
        let cached = cache.get("turn1", "hello").unwrap();
        assert_eq!(cached.len(), 1);
        assert_eq!(cached.get("a.png").map(String::as_str), Some("file://a.png"));
        assert!(cache.get("turn1", "changed").is_none());
        assert!(cache.get("turn1", "hello").is_none());
    }

    #[core::prelude::v1::test]
    fn evicts_oldest_entries_by_image_count() {
        let mut cache = HistoryImageCache::new();
        for index in 0..130 {
            cache.set(
                &format!("k{index}"),
                "t",
                &[(format!("s{index}"), format!("u{index}"))],
            );
        }
        assert!(cache.get("k0", "t").is_none());
        assert!(cache.get("k1", "t").is_none());
        assert!(cache.get("k2", "t").is_some());
        assert_eq!(cache.get("k129", "t").unwrap().len(), 1);
        // k2 was read, making it recent; another insert evicts k3 instead.
        cache.set("k130", "t", &[("s".to_string(), "u".to_string())]);
        assert!(cache.get("k3", "t").is_none());
        assert!(cache.get("k2", "t").is_some());
    }

    #[core::prelude::v1::test]
    fn rejects_oversized_or_empty_sets_without_keeping_old() {
        let mut cache = HistoryImageCache::new();
        cache.set("k", "t", &[("s".to_string(), "u".to_string())]);
        cache.set("k", "t", &[]);
        assert!(cache.get("k", "t").is_none());
        let many: Vec<(String, String)> = (0..129)
            .map(|index| (format!("s{index}"), format!("u{index}")))
            .collect();
        cache.set("big", "t", &many);
        assert!(cache.get("big", "t").is_none());
    }
}