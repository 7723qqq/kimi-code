//! Port of `packages/app-composer/src/features/link/metadata.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use super::url::format_resolved_link_label;

pub const TS_SOURCE: &str = "packages/app-composer/src/features/link/metadata.ts";
pub const TS_LINES: usize = 45;

pub const CACHE_MAX: usize = 200;
pub const CACHE_TTL_MS: f64 = 10.0 * 60_000.0;

/// Synchronous model of `LinkTitleResolver` (`(href) => Promise<string | null>`).
pub type LinkTitleResolver = dyn FnMut(&str) -> Option<String>;

#[derive(Clone, Debug, PartialEq)]
struct CacheEntry {
    href: String,
    at: f64,
    label: String,
}

pub struct LinkTitleResolverState {
    fetch_title: Box<dyn FnMut(&str) -> Result<Option<String>, String>>,
    now: Box<dyn FnMut() -> f64>,
    cache: Vec<CacheEntry>,
}

impl LinkTitleResolverState {
    pub fn resolve(&mut self, href: &str) -> Option<String> {
        let now = (self.now)();
        if let Some(cached) = self.cache.iter().find(|entry| entry.href == href) {
            if now - cached.at < CACHE_TTL_MS {
                return Some(cached.label.clone());
            }
        }
        let raw = match (self.fetch_title)(href) {
            Ok(raw) => raw,
            Err(_) => return None,
        };
        let label = format_resolved_link_label(href, raw.as_deref())?;
        let at = (self.now)();
        if let Some(index) = self.cache.iter().position(|entry| entry.href == href) {
            self.cache.remove(index);
        }
        self.cache.push(CacheEntry { href: href.to_string(), at, label: label.clone() });
        while self.cache.len() > CACHE_MAX {
            self.cache.remove(0);
        }
        Some(label)
    }
}

pub fn create_link_title_resolver(
    fetch_title: impl FnMut(&str) -> Result<Option<String>, String> + 'static,
    now: impl FnMut() -> f64 + 'static,
) -> LinkTitleResolverState {
    LinkTitleResolverState {
        fetch_title: Box::new(fetch_title),
        now: Box::new(now),
        cache: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn caches_formats_ttl_and_failures() {
        let calls = std::rc::Rc::new(std::cell::Cell::new(0usize));
        let calls_cb = calls.clone();
        let clock = std::rc::Rc::new(std::cell::Cell::new(0.0f64));
        let clock_cb = clock.clone();
        let mut resolver = create_link_title_resolver(
            move |href| {
                calls_cb.set(calls_cb.get() + 1);
                if href.contains("/pull/42") {
                    Ok(Some("Add link pills · Pull Request #42 · example-org/example-repo".into()))
                } else if href.contains("/pull/7") {
                    Err("offline".into())
                } else {
                    Ok(None)
                }
            },
            move || clock_cb.get(),
        );
        let url = "https://github.com/example-org/example-repo/pull/42";
        assert_eq!(resolver.resolve(url).as_deref(), Some("#42 Add link pills"));
        assert_eq!(resolver.resolve(url).as_deref(), Some("#42 Add link pills"));
        assert_eq!(calls.get(), 1);
        clock.set(CACHE_TTL_MS - 1.0);
        assert_eq!(resolver.resolve(url).as_deref(), Some("#42 Add link pills"));
        assert_eq!(calls.get(), 1);
        clock.set(CACHE_TTL_MS);
        assert_eq!(resolver.resolve(url).as_deref(), Some("#42 Add link pills"));
        assert_eq!(calls.get(), 2);
        assert_eq!(resolver.resolve("https://github.com/example-org/example-repo/pull/7"), None);
        assert_eq!(resolver.resolve("https://example.com/"), None);
        assert_eq!(calls.get(), 4);
    }

    #[core::prelude::v1::test]
    fn evicts_oldest_cache_entries_beyond_the_cap() {
        let clock = std::rc::Rc::new(std::cell::Cell::new(1.0f64));
        let clock_cb = clock.clone();
        let calls = std::rc::Rc::new(std::cell::Cell::new(0usize));
        let calls_cb = calls.clone();
        let mut resolver = create_link_title_resolver(
            move |href| {
                calls_cb.set(calls_cb.get() + 1);
                Ok(Some(format!("Title {href}")))
            },
            move || clock_cb.get(),
        );
        for index in 0..CACHE_MAX + 2 {
            let href = format!("https://example.com/{index}");
            assert_eq!(resolver.resolve(&href).as_deref(), Some(format!("Title {href}").as_str()));
        }
        let first = "https://example.com/0";
        assert_eq!(resolver.resolve(first).as_deref(), Some("Title https://example.com/0"));
        assert_eq!(calls.get(), CACHE_MAX + 3);
        let recent = format!("https://example.com/{}", CACHE_MAX + 1);
        assert_eq!(resolver.resolve(&recent).as_deref(), Some(format!("Title {recent}").as_str()));
        assert_eq!(calls.get(), CACHE_MAX + 3);
    }
}
