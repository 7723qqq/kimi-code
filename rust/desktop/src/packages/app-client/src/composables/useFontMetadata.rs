//! Port of `packages/app-client/src/composables/useFontMetadata.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::lib::font_metadata::{read_font_metadata, FontMetadata};
use std::collections::{HashMap, VecDeque};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/useFontMetadata.ts";
pub const TS_LINES: usize = 87;

#[derive(Clone, Debug)]
pub struct LocalFontFace {
    pub postscript_name: String,
    pub blob: Option<Result<Vec<u8>, String>>,
}

impl LocalFontFace {
    pub fn new(postscript_name: &str, bytes: Option<Vec<u8>>) -> Self {
        Self { postscript_name: postscript_name.to_string(), blob: bytes.map(Ok) }
    }
    pub fn failing(postscript_name: &str, error: &str) -> Self {
        Self { postscript_name: postscript_name.to_string(), blob: Some(Err(error.to_string())) }
    }
}

pub trait FontMetadataHost {
    fn get_local_font_face(&mut self, family: &str) -> Option<LocalFontFace>;
    fn read_metadata(&mut self, data: &[u8], postscript_name: Option<&str>) -> Result<FontMetadata, String> {
        read_font_metadata(data, postscript_name)
    }
}

#[derive(Default)]
pub struct DesktopFontMetadataHost;

impl FontMetadataHost for DesktopFontMetadataHost {
    fn get_local_font_face(&mut self, family: &str) -> Option<LocalFontFace> {
        match crate::packages::app_core::src::composables::native_fonts::font_bytes(family) {
            Ok((name, bytes)) => Some(LocalFontFace::new(&name, Some(bytes.as_ref().clone()))),
            Err(error) if crate::packages::app_core::src::composables::useLocalFonts::get_local_font_face(family).is_some() => Some(LocalFontFace::failing(family, &error)),
            Err(_) => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FontMetadataStatus { Loading, Ready, Unavailable }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontMetadataEntry {
    pub status: FontMetadataStatus,
    pub metadata: Option<FontMetadata>,
    pub face: Option<String>,
}

#[derive(Clone, Debug)]
struct Job { family: String, priority: bool }

pub struct FontMetadataQueue {
    pub entries: HashMap<String, FontMetadataEntry>,
    pending: Vec<String>,
    queue: VecDeque<Job>,
    kept: Vec<String>,
    active: usize,
}

impl Default for FontMetadataQueue { fn default() -> Self { Self::new() } }

impl FontMetadataQueue {
    pub fn new() -> Self {
        Self { entries: HashMap::new(), pending: Vec::new(), queue: VecDeque::new(), kept: Vec::new(), active: 0 }
    }

    fn pump(&mut self, host: &mut dyn FontMetadataHost) {
        while self.active < 2 && !self.queue.is_empty() {
            let job = self.queue.pop_front().unwrap();
            self.active += 1;
            let Some(face) = host.get_local_font_face(&job.family) else {
                self.active -= 1;
                continue;
            };
            let result = match &face.blob {
                Some(Ok(bytes)) => host.read_metadata(bytes, Some(&face.postscript_name)).map(|m| (m, face.postscript_name.clone())),
                Some(Err(error)) => Err(error.clone()),
                None => Err("Font data is unavailable".into()),
            };
            self.active -= 1;
            self.pending.retain(|family| family != &job.family);
            match result {
                Ok((metadata, postscript_name)) => {
                    self.entries.insert(job.family, FontMetadataEntry { status: FontMetadataStatus::Ready, metadata: Some(metadata), face: Some(postscript_name) });
                }
                Err(_) => {
                    self.entries.insert(job.family, FontMetadataEntry { status: FontMetadataStatus::Unavailable, metadata: None, face: None });
                }
            }
        }
    }

    fn request(&mut self, host: &mut dyn FontMetadataHost, family: &str, priority: bool, keep: bool) {
        if keep && !self.kept.iter().any(|f| f == family) {
            self.kept.push(family.to_string());
        }
        if self.pending.iter().any(|f| f == family) {
            if priority {
                if let Some(index) = self.queue.iter().position(|job| job.family == family) {
                    if index > 0 {
                        if let Some(job) = self.queue.remove(index) {
                            self.queue.push_front(job);
                        }
                    }
                }
            }
            return;
        }
        if self.entries.contains_key(family) { return; }
        let Some(_) = host.get_local_font_face(family) else { return; };
        self.entries.insert(family.to_string(), FontMetadataEntry { status: FontMetadataStatus::Loading, metadata: None, face: None });
        self.pending.push(family.to_string());
        let job = Job { family: family.to_string(), priority };
        if priority { self.queue.push_front(job); } else { self.queue.push_back(job); }
        self.pump(host);
    }

    pub fn ensure_font_metadata(&mut self, host: &mut dyn FontMetadataHost, family: &str, priority: bool) {
        self.request(host, family, priority, true);
    }

    pub fn preview_font_metadata(&mut self, host: &mut dyn FontMetadataHost, family: &str) {
        self.request(host, family, true, false);
    }

    pub fn release_font_metadata(&mut self, family: &str) {
        if self.kept.iter().any(|f| f == family) { return; }
        let Some(index) = self.queue.iter().position(|job| job.family == family) else { return; };
        self.queue.remove(index);
        self.pending.retain(|f| f != family);
        self.entries.remove(family);
    }

    pub fn entry(&self, family: &str) -> Option<&FontMetadataEntry> {
        self.entries.get(family)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Host { faces: HashMap<String, LocalFontFace> }
    impl FontMetadataHost for Host {
        fn get_local_font_face(&mut self, family: &str) -> Option<LocalFontFace> { self.faces.get(family).cloned() }
        fn read_metadata(&mut self, data: &[u8], postscript_name: Option<&str>) -> Result<FontMetadata, String> {
            if data == b"bad" { return Err("bad font".into()); }
            let mut metadata = FontMetadata::default();
            metadata.names.push(crate::packages::app_core::src::lib::font_metadata::FontNameRecord { id: 1, language: "en".into(), text: format!("{}:{}", postscript_name.unwrap_or(""), data.len()) });
            Ok(metadata)
        }
    }

    #[core::prelude::v1::test]
    fn resolves_ready_unavailable_and_missing_fonts() {
        let mut faces = HashMap::new();
        faces.insert("Good".to_string(), LocalFontFace::new("GoodPS", Some(b"font".to_vec())));
        faces.insert("Bad".to_string(), LocalFontFace::new("BadPS", Some(b"bad".to_vec())));
        faces.insert("NoData".to_string(), LocalFontFace::new("NoPS", None));
        let mut host = Host { faces };
        let mut queue = FontMetadataQueue::new();
        queue.ensure_font_metadata(&mut host, "Good", true);
        let ready = queue.entry("Good").unwrap();
        assert_eq!(ready.status, FontMetadataStatus::Ready);
        assert_eq!(ready.face.as_deref(), Some("GoodPS"));
        assert_eq!(ready.metadata.as_ref().unwrap().names[0].text, "GoodPS:4");
        host.faces.insert("Bad".to_string(), LocalFontFace::failing("BadPS", "decode failed"));
        queue.preview_font_metadata(&mut host, "Bad");
        assert_eq!(queue.entry("Bad").unwrap().status, FontMetadataStatus::Unavailable);
        queue.ensure_font_metadata(&mut host, "NoData", false);
        assert_eq!(queue.entry("NoData").unwrap().status, FontMetadataStatus::Unavailable);
        queue.ensure_font_metadata(&mut host, "Missing", false);
        assert!(queue.entry("Missing").is_none());
        queue.ensure_font_metadata(&mut host, "Good", false);
        assert_eq!(queue.entries.len(), 3);
        queue.release_font_metadata("Good");
        assert!(queue.entry("Good").is_some());
    }
}