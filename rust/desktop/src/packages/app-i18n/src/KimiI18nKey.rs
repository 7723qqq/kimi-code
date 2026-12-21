//! Port of `packages/app-i18n/src/KimiI18nKey.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::collections::BTreeMap;

pub const TS_SOURCE: &str = "packages/app-i18n/src/KimiI18nKey.ts";
pub const TS_LINES: usize = 28;
pub const KIMI_I18N_KEY: &str = "symbol:KimiI18n";

pub type NamedValue = BTreeMap<String, String>;

pub trait KimiI18nApi {
    fn t(&self, key: &str, params: Option<&NamedValue>) -> String;
}

pub struct IdentityI18n;

impl KimiI18nApi for IdentityI18n {
    fn t(&self, key: &str, _params: Option<&NamedValue>) -> String {
        key.to_string()
    }
}

pub struct ProvidedI18n<F: Fn(&str, Option<&NamedValue>) -> String>(pub F);

impl<F: Fn(&str, Option<&NamedValue>) -> String> KimiI18nApi for ProvidedI18n<F> {
    fn t(&self, key: &str, params: Option<&NamedValue>) -> String {
        (self.0)(key, params)
    }
}

pub fn use_kimi_i18n(provided: Option<&dyn KimiI18nApi>) -> Box<dyn KimiI18nApi + '_> {
    match provided {
        Some(api) => Box::new(RefI18n(api)),
        None => Box::new(IdentityI18n),
    }
}

struct RefI18n<'a>(&'a dyn KimiI18nApi);

impl KimiI18nApi for RefI18n<'_> {
    fn t(&self, key: &str, params: Option<&NamedValue>) -> String {
        self.0.t(key, params)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn identity_and_provided_api() {
        let identity = use_kimi_i18n(None);
        assert_eq!(identity.t("common.ok", None), "common.ok");
        let mut params = BTreeMap::new();
        params.insert("n".to_string(), "2".to_string());
        let api = ProvidedI18n(|key: &str, p: Option<&NamedValue>| format!("{key}:{}", p.and_then(|m| m.get("n")).cloned().unwrap_or_default()));
        assert_eq!(api.t("lines", Some(&params)), "lines:2");
        let borrowed = use_kimi_i18n(Some(&api));
        assert_eq!(borrowed.t("lines", Some(&params)), "lines:2");
    }
}