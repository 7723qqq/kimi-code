//! Port of packages/app-composer/src/transcript/clipboardBridge.ts (stash model).

pub const STASH_TTL_MS: f64 = 60_000.0;

#[derive(Clone, Debug, PartialEq)]
pub struct ClipboardStash {
    pub plain_text: String,
    pub flavor: String,
    pub at: f64,
}

#[derive(Clone, Debug, Default)]
pub struct ClipboardFlavorStash {
    stash: Option<ClipboardStash>,
}

pub fn legacy_copy(stash: &mut ClipboardFlavorStash, plain_text: &str, flavor: Option<&str>, now: f64) {
    stash.record_copy(plain_text, flavor, now);
}

pub fn copy_text_with_flavor(stash: &mut ClipboardFlavorStash, plain_text: &str, flavor: Option<&str>, now: f64) {
    legacy_copy(stash, plain_text, flavor, now);
}

impl ClipboardFlavorStash {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn take_composer_clipboard_flavor(&mut self, plain_text: &str, now: f64) -> Option<String> {
        let stash = self.stash.take()?;
        if now - stash.at <= STASH_TTL_MS && stash.plain_text == plain_text {
            Some(stash.flavor)
        } else {
            None
        }
    }

    pub fn record_copy(&mut self, plain_text: &str, flavor: Option<&str>, now: f64) {
        self.stash = flavor.map(|flavor| ClipboardStash {
            plain_text: plain_text.to_string(),
            flavor: flavor.to_string(),
            at: now,
        });
    }

    pub fn has_stash(&self) -> bool {
        self.stash.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn returns_flavor_within_ttl_and_clears_stash() {
        let mut stash = ClipboardFlavorStash::new();
        stash.record_copy("hello", Some("kimi-code-composer"), 1000.0);
        assert_eq!(
            stash.take_composer_clipboard_flavor("hello", 1000.0 + STASH_TTL_MS).as_deref(),
            Some("kimi-code-composer")
        );
        assert!(!stash.has_stash());
        assert_eq!(stash.take_composer_clipboard_flavor("hello", 1001.0), None);
    }

    #[core::prelude::v1::test]
    fn rejects_mismatched_or_expired_or_flavorless_stash() {
        let mut stash = ClipboardFlavorStash::new();
        stash.record_copy("hello", Some("f"), 1000.0);
        assert_eq!(stash.take_composer_clipboard_flavor("other", 1001.0), None);
        assert!(!stash.has_stash());
        stash.record_copy("hello", Some("f"), 1000.0);
        assert_eq!(stash.take_composer_clipboard_flavor("hello", 1000.0 + STASH_TTL_MS + 0.1), None);
        stash.record_copy("hello", None, 1000.0);
        assert!(!stash.has_stash());
        assert_eq!(stash.take_composer_clipboard_flavor("hello", 1001.0), None);
    }
}