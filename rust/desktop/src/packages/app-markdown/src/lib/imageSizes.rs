//! Port of packages/app-markdown/src/lib/imageSizes.ts (stateful part).
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

use std::collections::HashMap;

pub const IMAGE_PLACEHOLDER: &str = "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";

pub type ImageSize = (u32, u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ImageSizeInfo {
    pub pending: bool,
    pub size: Option<ImageSize>,
}

const PENDING_PREFIX: &str = concat!(
    "data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7",
    "#"
);

pub fn pending_image_src(index: usize) -> String {
    format!("{}{}", PENDING_PREFIX, index)
}

pub fn pending_image_index(src: &str) -> Option<usize> {
    let rest = src.strip_prefix(PENDING_PREFIX)?;
    if rest.is_empty() || !rest.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    rest.parse::<usize>().ok()
}

#[derive(Default)]
pub struct MarkdownImageSizes {
    sizes: HashMap<String, ImageSize>,
}

impl MarkdownImageSizes {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn lookup<S: Fn(&str) -> (String, bool)>(&self, src: &str, source_of: &S) -> ImageSizeInfo {
        let (key, pending) = source_of(src);
        ImageSizeInfo { pending, size: self.sizes.get(&key).copied() }
    }

    pub fn remember<S: Fn(&str) -> (String, bool)>(&mut self, src: &str, width: u32, height: u32, source_of: &S) {
        if !(width > 1 && height > 1) {
            return;
        }
        let (key, pending) = source_of(src);
        if pending {
            return;
        }
        if self.sizes.get(&key) == Some(&(width, height)) {
            return;
        }
        self.sizes.insert(key, (width, height));
    }
}

pub fn create_markdown_image_sizes() -> MarkdownImageSizes {
    MarkdownImageSizes::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn round_trips_pending_image_indices() {
        let src = pending_image_src(7);
        assert!(src.starts_with(IMAGE_PLACEHOLDER));
        assert_eq!(pending_image_index(&src), Some(7));
        assert_eq!(pending_image_index(IMAGE_PLACEHOLDER), None);
        assert_eq!(pending_image_index("data:image/png;base64,x"), None);
    }
}