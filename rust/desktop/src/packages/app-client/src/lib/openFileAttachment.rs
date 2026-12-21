//! Port of packages/app-client/src/lib/openFileAttachment.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenFileAttachmentResult {
    Previewed,
    Unsupported,
    Failed,
}

const TEXT_PREVIEW_EXTS: [&str; 31] = [
    "txt", "md", "markdown", "log", "json", "yaml", "yml", "csv", "tsv", "ts", "mts", "tsx", "jsx", "css", "py",
    "go", "rs", "java", "c", "h", "cc", "cpp", "hpp", "sh", "zsh", "sql", "toml", "ini", "cfg", "conf", "vue",
];
const IMAGE_PREVIEW_EXTS: [&str; 8] = ["png", "jpg", "jpeg", "gif", "webp", "avif", "bmp", "ico"];
const TEXT_PLAIN: &str = "text/plain;charset=utf-8";

fn safe_preview_mime_impl(name: Option<&str>, media_type: Option<&str>) -> Option<String> {
    let mime = media_type.unwrap_or("").to_ascii_lowercase();
    if is_safe_media_mime(&mime) {
        return Some(mime);
    }
    if mime.starts_with("text/") {
        return if mime == "text/html" { None } else { Some(TEXT_PLAIN.to_string()) };
    }
    let ext = name.and_then(|n| {
        let (_, tail) = n.rsplit_once('.')?;
        let valid = !tail.is_empty() && tail.len() <= 8 && tail.chars().all(|c| c.is_ascii_alphanumeric());
        valid.then(|| tail.to_ascii_lowercase())
    })?;
    if TEXT_PREVIEW_EXTS.contains(&ext.as_str()) {
        return Some(TEXT_PLAIN.to_string());
    }
    if IMAGE_PREVIEW_EXTS.contains(&ext.as_str()) {
        let mime = match ext.as_str() {
            "jpg" => "image/jpeg",
            "ico" => "image/x-icon",
            other => return Some(format!("image/{}", other)),
        };
        return Some(mime.to_string());
    }
    if ext == "pdf" {
        return Some("application/pdf".to_string());
    }
    None
}

pub fn safe_preview_mime(name: Option<&str>, media_type: Option<&str>) -> Option<String> {
    safe_preview_mime_impl(name, media_type)
}

fn is_safe_media_mime(mime: &str) -> bool {
    if mime == "application/pdf" {
        return true;
    }
    if let Some(rest) = mime.strip_prefix("image/") {
        return matches!(
            rest,
            "png" | "jpeg" | "jpg" | "gif" | "webp" | "avif" | "bmp" | "x-icon" | "vnd.microsoft.icon"
        );
    }
    if let Some(rest) = mime.strip_prefix("video/").or_else(|| mime.strip_prefix("audio/")) {
        return !rest.is_empty() && rest.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '+' | '-'));
    }
    false
}

#[cfg(test)]
mod tests {
    use super::safe_preview_mime;

    #[core::prelude::v1::test]
    fn resolves_safe_preview_mime_types() {
        assert_eq!(safe_preview_mime(Some("a.png"), None).as_deref(), Some("image/png"));
        assert_eq!(safe_preview_mime(None, Some("image/jpg")).as_deref(), Some("image/jpg"));
        assert_eq!(safe_preview_mime(Some("a.md"), None).as_deref(), Some("text/plain;charset=utf-8"));
        assert_eq!(safe_preview_mime(Some("a.ico"), None).as_deref(), Some("image/x-icon"));
        assert_eq!(safe_preview_mime(Some("a.pdf"), None).as_deref(), Some("application/pdf"));
        assert_eq!(safe_preview_mime(None, Some("text/html")), None);
        assert_eq!(safe_preview_mime(Some("a.exe"), Some("application/octet-stream")), None);
    }
}