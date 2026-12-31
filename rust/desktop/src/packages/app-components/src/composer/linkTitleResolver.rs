//! Port of `packages/app-components/src/composer/linkTitleResolver.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_composer::src::features::link::metadata::{
    create_link_title_resolver, LinkTitleResolverState,
};

pub const TS_SOURCE: &str = "packages/app-components/src/composer/linkTitleResolver.ts";
pub const TS_LINES: usize = 7;

pub const TS_FUNCTIONS: &[&str] = &[];

pub const RESOLVE_COMPOSER_LINK_TITLE_KEY: &str = "resolveComposerLinkTitle";

/// Rust counterpart of the module-scope `resolveComposerLinkTitle` value:
/// callers build it from their metadata fetcher (the TS module wires
/// `getKimiWebApi().getUrlMetadata(href).title`).
pub fn create_composer_link_title_resolver(
    fetch_title: impl FnMut(&str) -> Result<Option<String>, String> + 'static,
    now: impl FnMut() -> f64 + 'static,
) -> LinkTitleResolverState {
    create_link_title_resolver(fetch_title, now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn resolves_titles_through_the_shared_resolver() {
        let calls = std::rc::Rc::new(std::cell::Cell::new(0usize));
        let calls_cb = calls.clone();
        let mut resolver = create_composer_link_title_resolver(
            move |href| {
                calls_cb.set(calls_cb.get() + 1);
                if href == "https://example.com/article" {
                    Ok(Some("Example Article".into()))
                } else {
                    Ok(None)
                }
            },
            || 1_000.0,
        );
        assert_eq!(resolver.resolve("https://example.com/article").as_deref(), Some("Example Article"));
        assert_eq!(resolver.resolve("https://example.com/article").as_deref(), Some("Example Article"));
        assert_eq!(calls.get(), 1);
        assert_eq!(resolver.resolve("https://example.com/missing"), None);
    }
}
