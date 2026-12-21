//! Port of packages/app-core/src/lib/mediaMime.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

const MODEL_SUPPORTED_IMAGE_MIMES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];

pub fn is_model_supported_image_mime(mime: &str) -> bool {
    let base = mime
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let normalized = if base == "image/jpg" { "image/jpeg" } else { base.as_str() };
    MODEL_SUPPORTED_IMAGE_MIMES.contains(&normalized)
}

#[cfg(test)]
mod tests {
    use super::is_model_supported_image_mime;

    #[core::prelude::v1::test]
    fn normalizes_jpg_and_parameters() {
        assert!(is_model_supported_image_mime("image/jpg"));
        assert!(is_model_supported_image_mime(" IMAGE/PNG ; charset=binary"));
        assert!(is_model_supported_image_mime("image/webp"));
        assert!(!is_model_supported_image_mime("image/svg+xml"));
        assert!(!is_model_supported_image_mime("text/plain"));
    }
}