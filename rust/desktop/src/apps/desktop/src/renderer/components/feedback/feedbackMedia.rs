//! Port of `apps/desktop/src/renderer/components/feedback/feedbackMedia.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/feedback/feedbackMedia.ts";
pub const TS_LINES: usize = 28;
pub const FEEDBACK_MEDIA_LIMIT: usize = 5;

pub fn native_feedback_mime(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or("").to_ascii_lowercase().as_str() {
        "png" => "image/png", "jpg" | "jpeg" => "image/jpeg", "gif" => "image/gif",
        "webp" => "image/webp", "bmp" => "image/bmp", "avif" => "image/avif",
        "svg" => "image/svg+xml", "ico" => "image/x-icon", "tif" | "tiff" => "image/tiff",
        "heic" => "image/heic", "heif" => "image/heif", "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime", "webm" => "video/webm", "mkv" => "video/x-matroska",
        "avi" => "video/x-msvideo", "ogv" => "video/ogg", "mpeg" | "mpg" => "video/mpeg",
        _ => "application/octet-stream",
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeedbackMedia {
    pub kind: String,
    pub name: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeedbackFileInput {
    pub mime_type: String,
    pub size: u64,
    pub name: String,
}

pub fn add_feedback_media(
    items: &mut Vec<FeedbackMedia>,
    files: &[FeedbackFileInput],
    create_object_url: &impl Fn(&FeedbackFileInput) -> String,
) -> Vec<String> {
    let mut errors: Vec<String> = Vec::new();
    let mut push_error = |err: &str| {
        if !errors.iter().any(|e| e == err) {
            errors.push(err.to_string());
        }
    };
    for file in files {
        let kind = file.mime_type.split('/').next().unwrap_or("");
        if kind != "image" && kind != "video" {
            push_error("feedback.mediaType");
        } else if file.size == 0 {
            push_error("feedback.emptyMedia");
        } else if items.len() >= FEEDBACK_MEDIA_LIMIT {
            push_error("feedback.mediaCount");
        } else if kind == "video" && items.iter().any(|item| item.kind == "video") {
            push_error("feedback.videoCount");
        } else if file.size > (if kind == "image" { 10 } else { 100 }) * 1024 * 1024 {
            push_error(if kind == "image" { "feedback.imageSize" } else { "feedback.videoSize" });
        } else {
            items.push(FeedbackMedia { kind: kind.to_string(), name: file.name.clone(), url: create_object_url(file) });
        }
    }
    errors
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn enforces_types_limits_and_counts() {
        let url = |f: &FeedbackFileInput| format!("blob:{}", f.name);
        let mut items = Vec::new();
        let errs = add_feedback_media(&mut items, &[
            FeedbackFileInput { mime_type: "text/plain".into(), size: 1, name: "a".into() },
            FeedbackFileInput { mime_type: "image/png".into(), size: 0, name: "b".into() },
            FeedbackFileInput { mime_type: "image/png".into(), size: 11 * 1024 * 1024, name: "c".into() },
            FeedbackFileInput { mime_type: "image/png".into(), size: 10, name: "d".into() },
        ], &url);
        assert_eq!(errs, vec!["feedback.mediaType", "feedback.emptyMedia", "feedback.imageSize"]);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].url, "blob:d");
        let errs2 = add_feedback_media(&mut items, &[
            FeedbackFileInput { mime_type: "video/mp4".into(), size: 10, name: "v1".into() },
            FeedbackFileInput { mime_type: "video/mp4".into(), size: 10, name: "v2".into() },
        ], &url);
        assert_eq!(errs2, vec!["feedback.videoCount"]);
        let errs3 = add_feedback_media(&mut items, &[FeedbackFileInput { mime_type: "image/jpeg".into(), size: 1, name: "x".into() }], &url);
        assert!(errs3.is_empty());
        let _ = add_feedback_media(&mut items, &[FeedbackFileInput { mime_type: "image/jpeg".into(), size: 1, name: "y".into() }], &url);
        let errs4 = add_feedback_media(&mut items, &[FeedbackFileInput { mime_type: "image/jpeg".into(), size: 1, name: "z".into() }], &url);
        assert!(errs4.is_empty());
        assert_eq!(items.len(), FEEDBACK_MEDIA_LIMIT);
        let errs5 = add_feedback_media(&mut items, &[FeedbackFileInput { mime_type: "image/jpeg".into(), size: 1, name: "w".into() }], &url);
        assert_eq!(errs5, vec!["feedback.mediaCount"]);
    }
}