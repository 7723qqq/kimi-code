//! Port of `packages/app-ui/src/components/ui/Favicon.vue` (24 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::packages::app_core::src::lib::favicon_ink::{FaviconInk, FaviconInkCache};

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/Favicon.vue";
pub const TS_LINES: usize = 24;

pub const TS_FUNCTIONS: &[&str] = &["onLoad"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, PartialEq)]
pub struct Props {
    pub src: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FaviconState {
    pub ink: Option<FaviconInk>,
}

impl FaviconState {
    pub fn new(src: &str, cache: &FaviconInkCache) -> Self {
        Self { ink: cache.known_favicon_ink(src).flatten() }
    }

    pub fn watch_src(&mut self, src: &str, cache: &FaviconInkCache) {
        self.ink = cache.known_favicon_ink(src).flatten();
    }

    pub fn on_load(&mut self, src: &str, cache: &mut FaviconInkCache, sample: impl FnOnce() -> Option<FaviconInk>) {
        self.ink = cache.read_favicon_ink(src, sample);
    }

    pub fn ink_class(&self) -> &'static str {
        match self.ink {
            Some(FaviconInk::Dark) => "ink-dark",
            Some(FaviconInk::Light) => "ink-light",
            None => "ink-unknown",
        }
    }
}

impl Props {
    pub fn favicon_el(&self, state: &FaviconState) -> AnyElement {
        div()
            .id(state.ink_class())
            .child(img(self.src.clone()))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn reads_known_ink_and_samples_on_load() {
        let src = "data:image/png;base64,AAAA";
        let mut cache = FaviconInkCache::new();
        let mut state = FaviconState::new(src, &cache);
        assert_eq!(state.ink, None);
        assert_eq!(state.ink_class(), "ink-unknown");
        state.on_load(src, &mut cache, || Some(FaviconInk::Dark));
        assert_eq!(state.ink, Some(FaviconInk::Dark));
        assert_eq!(state.ink_class(), "ink-dark");
        let mut restored = FaviconState::new(src, &cache);
        assert_eq!(restored.ink, Some(FaviconInk::Dark));
        restored.watch_src("https://example.com/favicon.ico", &cache);
        assert_eq!(restored.ink, None);
    }

    #[core::prelude::v1::test]
    fn light_ink_class_matches_light_verdict() {
        let src = "data:image/png;base64,BBBB";
        let mut cache = FaviconInkCache::new();
        let mut state = FaviconState::default();
        state.on_load(src, &mut cache, || Some(FaviconInk::Light));
        assert_eq!(state.ink_class(), "ink-light");
    }
}
