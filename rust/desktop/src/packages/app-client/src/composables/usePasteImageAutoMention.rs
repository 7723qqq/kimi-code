//! Port of `packages/app-client/src/composables/usePasteImageAutoMention.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::sync::atomic::{AtomicBool, Ordering};

pub const TS_SOURCE: &str = "packages/app-client/src/composables/usePasteImageAutoMention.ts";
pub const TS_LINES: usize = 38;
pub const KEY_PASTE_IMAGE_AUTO_MENTION: &str = "kimi-web.paste-image-auto-mention";

static PASTE_IMAGE_AUTO_MENTION: AtomicBool = AtomicBool::new(false);

fn storage_get<F: Fn(&str) -> Option<String>>(read: F, key: &str) -> Option<String> {
    read(key)
}

fn storage_set<F: FnMut(&str, &str)>(mut write: F, key: &str, value: &str) {
    write(key, value);
}

pub fn use_paste_image_auto_mention() -> bool {
    paste_image_auto_mention()
}

pub fn load_paste_image_auto_mention(value: Option<&str>) -> bool {
    value == Some("1")
}

pub fn init_paste_image_auto_mention(stored: Option<&str>) -> bool {
    let v = load_paste_image_auto_mention(stored);
    PASTE_IMAGE_AUTO_MENTION.store(v, Ordering::SeqCst);
    v
}

pub fn set_paste_image_auto_mention(on: bool, storage_set: &impl Fn(&str, &str) -> bool) -> bool {
    PASTE_IMAGE_AUTO_MENTION.store(on, Ordering::SeqCst);
    let _ = storage_set(KEY_PASTE_IMAGE_AUTO_MENTION, if on { "1" } else { "0" });
    on
}

pub fn paste_image_auto_mention() -> bool {
    PASTE_IMAGE_AUTO_MENTION.load(Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn reads_flag_and_swallows_storage_errors() {
        assert!(!load_paste_image_auto_mention(None));
        assert!(load_paste_image_auto_mention(Some("1")));
        init_paste_image_auto_mention(None);
        let stored = std::cell::RefCell::new(Vec::<(String, String)>::new());
        set_paste_image_auto_mention(true, &|k, v| { stored.borrow_mut().push((k.into(), v.into())); true });
        assert!(paste_image_auto_mention());
        assert_eq!(stored.borrow()[0], ("kimi-web.paste-image-auto-mention".to_string(), "1".to_string()));
        set_paste_image_auto_mention(false, &|_, _| false);
        assert!(!paste_image_auto_mention());
    }
}