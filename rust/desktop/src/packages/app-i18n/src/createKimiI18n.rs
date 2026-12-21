//! Port of `packages/app-i18n/src/createKimiI18n.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

use std::collections::BTreeMap;

pub const TS_SOURCE: &str = "packages/app-i18n/src/createKimiI18n.ts";
pub const TS_LINES: usize = 28;
pub const LOCALE_STORAGE_KEY: &str = "kimi-locale";

pub type Locale = String;
pub type MessageValue = serde_json::Value;

fn locale_tree(locale: &str) -> MessageValue {
    use crate::packages::app_i18n::src::locales::{en, zh};
    use serde_json::Map;
    let mut map = Map::new();
    macro_rules! collect {
        ($m:ident) => {{
            let mut push = |k: &str, v: MessageValue| { map.insert(k.to_string(), v); };
            push("account", $m::account::locale_tree());
            push("admin", $m::admin::locale_tree());
            push("app", $m::app::locale_tree());
            push("approval", $m::approval::locale_tree());
            push("browser", $m::browser::locale_tree());
            push("browserReference", $m::browserReference::locale_tree());
            push("cliSessionImport", $m::cliSessionImport::locale_tree());
            push("commands", $m::commands::locale_tree());
            push("common", $m::common::locale_tree());
            push("composer", $m::composer::locale_tree());
            push("conversation", $m::conversation::locale_tree());
            push("devices", $m::devices::locale_tree());
            push("diff", $m::diff::locale_tree());
            push("feedback", $m::feedback::locale_tree());
            push("filePreview", $m::filePreview::locale_tree());
            push("fileTree", $m::fileTree::locale_tree());
            push("header", $m::header::locale_tree());
            push("inspector", $m::inspector::locale_tree());
            push("layout", $m::layout::locale_tree());
            push("login", $m::login::locale_tree());
            push("mediaPreview", $m::mediaPreview::locale_tree());
            push("mention", $m::mention::locale_tree());
            push("mobile", $m::mobile::locale_tree());
            push("model", $m::model::locale_tree());
            push("onboarding", $m::onboarding::locale_tree());
            push("panel", $m::panel::locale_tree());
            push("providers", $m::providers::locale_tree());
            push("question", $m::question::locale_tree());
            push("remoteControl", $m::remoteControl::locale_tree());
            push("selection", $m::selection::locale_tree());
            push("serverAuth", $m::serverAuth::locale_tree());
            push("sessions", $m::sessions::locale_tree());
            push("settings", $m::settings::locale_tree());
            push("shortcuts", $m::shortcuts::locale_tree());
            push("sidebar", $m::sidebar::locale_tree());
            push("sideChat", $m::sideChat::locale_tree());
            push("status", $m::status::locale_tree());
            push("tasks", $m::tasks::locale_tree());
            push("terminal", $m::terminal::locale_tree());
            push("theme", $m::theme::locale_tree());
            push("thinking", $m::thinking::locale_tree());
            push("tools", $m::tools::locale_tree());
            push("warnings", $m::warnings::locale_tree());
            push("workspace", $m::workspace::locale_tree());
            push("worktree", $m::worktree::locale_tree());
            push("worktreeCreate", $m::worktreeCreate::locale_tree());
            push("worktreeManage", $m::worktreeManage::locale_tree());
            push("worktreeSession", $m::worktreeSession::locale_tree());
        }};
    }
    if locale == "zh" {
        collect!(zh);
    } else {
        collect!(en);
    }
    MessageValue::Object(map)
}

pub fn default_messages() -> BTreeMap<String, MessageValue> {
    let mut messages = BTreeMap::new();
    messages.insert("en".to_string(), locale_tree("en"));
    messages.insert("zh".to_string(), locale_tree("zh"));
    messages
}

pub fn create_default_kimi_i18n(locale: Option<&str>) -> KimiI18n {
    KimiI18n::new(locale, default_messages())
}

pub fn detect_with(stored: Option<&str>, navigator_language: Option<&str>) -> Locale {
    crate::packages::i18n_shared::src::detect::detect_locale_web_with(stored, navigator_language)
}

pub fn detect() -> Locale {
    detect_with(None, None)
}

pub struct KimiI18n {
    locale: Locale,
    fallback_locale: Locale,
    messages: BTreeMap<String, MessageValue>,
    warn_html_message: bool,
}

impl KimiI18n {
    pub fn new(locale: Option<&str>, messages: BTreeMap<String, MessageValue>) -> Self {
        Self {
            locale: locale.map(str::to_string).unwrap_or_else(detect),
            fallback_locale: "en".to_string(),
            messages,
            warn_html_message: false,
        }
    }

    pub fn t(&self, key: &str, params: Option<&std::collections::HashMap<String, String>>) -> String {
        let locale_data = self.messages.get(&self.locale).cloned().unwrap_or(serde_json::Value::Null);
        let fallback_data = self.messages.get(&self.fallback_locale).cloned().unwrap_or(serde_json::Value::Null);
        crate::packages::i18n_shared::src::core::translate(&locale_data, &fallback_data, key, params)
    }

    pub fn locale(&self) -> &str {
        &self.locale
    }

    pub fn set_locale(&mut self, locale: &str) {
        self.locale = locale.to_string();
    }

    pub fn fallback_locale(&self) -> &str {
        &self.fallback_locale
    }

    pub fn messages(&self) -> &BTreeMap<String, MessageValue> {
        &self.messages
    }

    pub fn warn_html_message(&self) -> bool {
        self.warn_html_message
    }
}

pub fn create_kimi_i18n(locale: Option<&str>, messages: BTreeMap<String, MessageValue>) -> KimiI18n {
    KimiI18n::new(locale, messages)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn translates_with_fallback_and_params() {
        let mut en = BTreeMap::new();
        en.insert("a".to_string(), json!("hi {{name}}"));
        let mut zh = BTreeMap::new();
        zh.insert("a".to_string(), json!("你好 {{name}}"));
        let mut messages = BTreeMap::new();
        messages.insert("en".to_string(), MessageValue::Object(en.into_iter().collect()));
        messages.insert("zh".to_string(), MessageValue::Object(zh.into_iter().collect()));
        let mut i18n = create_kimi_i18n(Some("zh"), messages.clone());
        let mut params = std::collections::HashMap::new();
        params.insert("name".to_string(), "Kim".to_string());
        assert_eq!(i18n.t("a", Some(&params)), "你好 Kim");
        assert_eq!(i18n.t("missing", None), "missing");
        i18n.set_locale("en");
        assert_eq!(i18n.locale(), "en");
        assert_eq!(i18n.t("a", Some(&params)), "hi Kim");
        let mut messages2 = messages;
        messages2.remove("en");
        let i18n2 = create_kimi_i18n(Some("zh"), messages2);
        assert_eq!(i18n2.fallback_locale(), "en");
        assert_eq!(detect_with(Some("zh"), Some("en-US")), "zh");
    }
}