//! Port of `apps/desktop/src/renderer/i18n/index.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::sync::{Mutex, OnceLock};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/i18n/index.ts";
pub const TS_LINES: usize = 25;
pub const LOCALE_STORAGE_KEY: &str = "kimi-locale";

pub const AVAILABLE_LOCALES: &[(&str, &str)] = &[("en", "English"), ("zh", "简体中文")];
pub type LocaleCode = String;

pub struct RendererI18n {
    pub locale: LocaleCode,
    pub i18n: crate::packages::app_i18n::src::createKimiI18n::KimiI18n,
    pub document_lang: String,
}

fn global_i18n() -> &'static Mutex<RendererI18n> {
    static STATE: OnceLock<Mutex<RendererI18n>> = OnceLock::new();
    STATE.get_or_init(|| {
        let locale = crate::packages::app_i18n::src::createKimiI18n::detect();
        let mut i18n = crate::packages::app_i18n::src::createKimiI18n::create_default_kimi_i18n(Some(&locale));
        i18n.set_locale(&locale);
        Mutex::new(RendererI18n { document_lang: locale.clone(), locale, i18n })
    })
}

pub fn is_valid_locale(locale: &str) -> bool {
    AVAILABLE_LOCALES.iter().any(|(code, _)| *code == locale)
}

pub fn sync_document_lang(locale: &str, set_document_lang: &impl Fn(&str)) {
    set_document_lang(locale);
}

pub fn set_locale(locale: &str, store: &impl Fn(&str, &str), set_document_lang: &impl Fn(&str)) -> bool {
    if !is_valid_locale(locale) {
        return false;
    }
    {
        let mut state = global_i18n().lock().unwrap();
        state.locale = locale.to_string();
        state.i18n.set_locale(locale);
        state.document_lang = locale.to_string();
    }
    store(LOCALE_STORAGE_KEY, locale);
    sync_document_lang(locale, set_document_lang);
    true
}

pub fn current_locale() -> String {
    global_i18n().lock().unwrap().locale.clone()
}

pub fn translate(key: &str, params: Option<&std::collections::HashMap<String, String>>) -> String {
    global_i18n().lock().unwrap().i18n.t(key, params)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[core::prelude::v1::test]
    fn sets_locale_stores_and_syncs_doc() {
        let stored = RefCell::new(Vec::<(String, String)>::new());
        let doc = RefCell::new(Vec::<String>::new());
        assert!(set_locale("zh", &|k, v| stored.borrow_mut().push((k.into(), v.into())), &|l| doc.borrow_mut().push(l.into())));
        assert_eq!(stored.borrow()[0], ("kimi-locale".to_string(), "zh".to_string()));
        assert_eq!(&*doc.borrow(), &["zh"]);
        assert_eq!(current_locale(), "zh");
        assert_eq!(translate("common.confirm", None), "确认");
        assert!(!set_locale("fr", &|_, _| {}, &|_| {}));
        assert!(set_locale("en", &|_, _| {}, &|_| {}));
        assert_eq!(translate("common.confirm", None), "Confirm");
    }
}