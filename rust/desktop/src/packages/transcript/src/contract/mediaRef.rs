//! Port of packages/transcript/src/contract/mediaRef.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use crate::prelude::Value;

pub const TS_SOURCE: &str = "packages/transcript/src/contract/mediaRef.ts";

const KIMI_FILE_SCHEME: &str = "kimi-file://";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaPathTagKind {
    Image,
    Video,
    Audio,
    File,
}

impl MediaPathTagKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Video => "video",
            Self::Audio => "audio",
            Self::File => "file",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MediaPathTagMatch {
    pub kind: MediaPathTagKind,
    pub path: String,
}

fn unescape_media_attribute(value: &str) -> String {
    value
        .replace("&quot;", "\"")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// Matches `/^\s*<(image|video|audio|file)\b[^>]*?\bpath="([^"]*)"[^>]*>(?:<\/\1>)?\s*$/`.
pub fn match_media_path_tag_text(text: &str) -> Option<MediaPathTagMatch> {
    let trimmed = text.trim();
    let rest = trimmed.strip_prefix('<')?;
    let tag_end = rest.find(|c: char| c == '>' || c.is_whitespace())?;
    let tag = &rest[..tag_end];
    let kind = match tag {
        "image" => MediaPathTagKind::Image,
        "video" => MediaPathTagKind::Video,
        "audio" => MediaPathTagKind::Audio,
        "file" => MediaPathTagKind::File,
        _ => return None,
    };
    let after_tag = &rest[tag_end..];
    let close = after_tag.find('>')?;
    // The opening tag content must not contain a nested '<'.
    let attrs = &after_tag[..close];
    if attrs.contains('<') {
        return None;
    }
    let trailing = &after_tag[close + 1..];
    let closing = format!("</{tag}>");
    let trailing = trailing.strip_suffix(closing.as_str()).unwrap_or(trailing);
    if !trailing.trim().is_empty() {
        return None;
    }
    // Find `path="..."` preceded by word boundary.
    let needle = "path=\"";
    let mut search = 0usize;
    let mut path_value: Option<&str> = None;
    let bytes = attrs.as_bytes();
    while let Some(found) = attrs[search..].find(needle) {
        let idx = search + found;
        let boundary_ok = idx == 0 || !(bytes[idx - 1].is_ascii_alphanumeric() || bytes[idx - 1] == b'_');
        if boundary_ok && (idx == 0 || bytes[idx - 1] == b' ' || bytes[idx - 1] == b'\t' || bytes[idx - 1] == b'\n' || bytes[idx - 1] == b'\r') {
            let val_start: usize = idx + needle.len();
            let val_end: usize = attrs[val_start..].find('"')? + val_start;
            path_value = Some(&attrs[val_start..val_end]);
            break;
        }
        search = idx + needle.len();
    }
    let path = path_value?;
    Some(MediaPathTagMatch {
        kind,
        path: unescape_media_attribute(path),
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DaemonFileRef {
    pub file_id: String,
}

pub fn parse_daemon_file_ref(url: &str) -> Option<DaemonFileRef> {
    let rest = url.strip_prefix(KIMI_FILE_SCHEME)?;
    let file_id = match rest.find('?') {
        Some(idx) => &rest[..idx],
        None => rest,
    };
    if file_id.is_empty() {
        None
    } else {
        Some(DaemonFileRef {
            file_id: file_id.to_string(),
        })
    }
}

pub fn parse_daemon_file_ref_file_id(url: &str) -> Option<String> {
    parse_daemon_file_ref(url).map(|r| r.file_id)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaRefPart {
    pub r#type: String,
    pub text: Option<String>,
    pub image_url: Option<Value>,
    pub video_url: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairingMediaKind {
    Image,
    Video,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DaemonFileRefPairing {
    pub kind: PairingMediaKind,
    pub r#ref: DaemonFileRef,
    pub name: Option<String>,
}

pub fn daemon_file_ref_from_pairing_part(part: &MediaRefPart) -> Option<DaemonFileRefPairing> {
    let (kind, media) = match part.r#type.as_str() {
        "image_url" => (PairingMediaKind::Image, part.image_url.as_ref()?),
        "video_url" => (PairingMediaKind::Video, part.video_url.as_ref()?),
        _ => return None,
    };
    let url = media.get("url")?.as_str()?;
    let r#ref = parse_daemon_file_ref(url)?;
    let name = media.get("name").and_then(|v| v.as_str()).map(|s| s.to_string());
    Some(DaemonFileRefPairing {
        kind,
        r#ref,
        name,
    })
}

#[cfg(test)]
mod tests {
    use super::{TS_SOURCE, MediaPathTagKind, MediaPathTagMatch, match_media_path_tag_text, DaemonFileRef, parse_daemon_file_ref, parse_daemon_file_ref_file_id, MediaRefPart, PairingMediaKind, DaemonFileRefPairing, daemon_file_ref_from_pairing_part};

    #[core::prelude::v1::test]
    fn media_path_tag_matching() {
        let m = match_media_path_tag_text("  <image path=\"/tmp/a.png\" />").unwrap();
        assert_eq!(m.kind, MediaPathTagKind::Image);
        assert_eq!(m.path, "/tmp/a.png");
        let m = match_media_path_tag_text("<file src=\"x\" path=\"a&amp;b\"></file>").unwrap();
        assert_eq!(m.path, "a&b");
        assert!(match_media_path_tag_text("<image path=\"x\"> trailing").is_none());
        assert!(match_media_path_tag_text("<sound path=\"x\">").is_none());
        assert!(match_media_path_tag_text("<image xpath=\"x\">").is_none());
    }

    #[core::prelude::v1::test]
    fn daemon_file_ref_parsing() {
        assert_eq!(
            parse_daemon_file_ref_file_id("kimi-file://abc123?name=x"),
            Some("abc123".to_string())
        );
        assert_eq!(parse_daemon_file_ref_file_id("kimi-file://"), None);
        assert_eq!(parse_daemon_file_ref_file_id("https://x"), None);
    }
}