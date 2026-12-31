//! Port of `packages/i18n-shared/src/web.ts` (146 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use super::core::translate;
use super::detect::{
    detect_locale_web, set_navigator_language, set_web_storage, web_storage_get_item,
    web_storage_remove_item, web_storage_set_item, WebStorage,
};
use super::types::{Locale, MessageValue};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

pub const TS_SOURCE: &str = "packages/i18n-shared/src/web.ts";
pub const TS_LINES: usize = 146;

pub const TS_FUNCTIONS: &[&str] = &["createI18n", "subscribe", "notifyAll", "t", "setLocale", "getLocale", "getMessages", "useLocale"];

pub const TS_EXPORTS: &[(&str, &str)] = &[
    ("CreateI18nWebOptions", "interface"),
    ("Listener", "type"),
    ("ReactGlobal", "type"),
    ("createI18n", "function"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CreateI18nWebOptions {
    pub initialLocale: Option<Locale>,
    pub storageKey: Option<String>,
    pub noDetect: bool,
}

pub type Listener = Arc<dyn Fn(&Locale) + Send + Sync + 'static>;

pub struct LocaleBinding {
    pub locale: Locale,
    pub set: Rc<dyn Fn(&str)>,
}

struct ListenerEntry {
    id: usize,
    listener: Listener,
}

struct I18nWebState {
    current_locale: Locale,
    storage_key: Option<String>,
    listeners: Vec<ListenerEntry>,
    next_listener_id: usize,
}

#[derive(Clone)]
pub struct Unsubscribe {
    state: Rc<RefCell<I18nWebState>>,
    id: usize,
}

impl Unsubscribe {
    pub fn unsubscribe(&self) -> bool {
        let mut state = self.state.borrow_mut();
        let before = state.listeners.len();
        state.listeners.retain(|entry| entry.id != self.id);
        state.listeners.len() != before
    }

    pub fn call(&self) -> bool {
        self.unsubscribe()
    }
}

fn param_to_string(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => {
            if let Some(int) = number.as_i64() {
                int.to_string()
            } else if let Some(float) = number.as_f64() {
                if float.is_finite() && float.fract() == 0.0 && float.abs() < 1e21 {
                    format!("{}", float as i64)
                } else {
                    format!("{float}")
                }
            } else {
                number.to_string()
            }
        }
        Value::Bool(flag) => flag.to_string(),
        Value::Null => "null".to_string(),
        other => other.to_string(),
    }
}

#[derive(Clone)]
pub struct I18nInstance {
    state: Rc<RefCell<I18nWebState>>,
    messages: Rc<HashMap<Locale, MessageValue>>,
}

impl I18nInstance {
    pub fn t(&self, key: &str, params: Option<&serde_json::Map<String, Value>>) -> String {
        let locale = self.get_locale();
        let locale_data = self
            .messages
            .get(&locale)
            .unwrap_or(&Value::Null);
        let fallback = self
            .messages
            .get("en")
            .unwrap_or(&Value::Null);
        let converted: Option<HashMap<String, String>> = params.map(|map| {
            map.iter()
                .map(|(key, value)| (key.clone(), param_to_string(value)))
                .collect()
        });
        translate(locale_data, fallback, key, converted.as_ref())
    }

    pub fn set_locale(&self, locale: &str) {
        let mut state = self.state.borrow_mut();
        if !self.messages.contains_key(locale) || locale == state.current_locale {
            return;
        }
        state.current_locale = locale.to_string();
        if let Some(storage_key) = state.storage_key.clone() {
            if !storage_key.is_empty() {
                if locale == "en" {
                    web_storage_remove_item(&storage_key);
                } else {
                    web_storage_set_item(&storage_key, locale);
                }
            }
        }
        let current = state.current_locale.clone();
        let listeners: Vec<Listener> = state
            .listeners
            .iter()
            .map(|entry| entry.listener.clone())
            .collect();
        drop(state);
        for listener in listeners {
            listener(&current);
        }
    }

    pub fn get_locale(&self) -> Locale {
        self.state.borrow().current_locale.clone()
    }

    pub fn get_messages(&self) -> HashMap<Locale, MessageValue> {
        (*self.messages).clone()
    }

    pub fn subscribe(&self, listener: Listener) -> Unsubscribe {
        let mut state = self.state.borrow_mut();
        let id = state.next_listener_id;
        state.next_listener_id += 1;
        state.listeners.push(ListenerEntry { id, listener });
        Unsubscribe {
            state: self.state.clone(),
            id,
        }
    }

    pub fn use_locale(&self) -> LocaleBinding {
        let locale = self.get_locale();
        let state = self.state.clone();
        let messages = self.messages.clone();
        let set: Rc<dyn Fn(&str)> = Rc::new(move |next: &str| {
            let instance = I18nInstance {
                state: state.clone(),
                messages: messages.clone(),
            };
            instance.set_locale(next);
        });
        LocaleBinding { locale, set }
    }
}

pub fn create_i18n(
    messages: HashMap<Locale, MessageValue>,
    options: CreateI18nWebOptions,
) -> I18nInstance {
    let storage_key = options.storageKey.clone();
    let current_locale = if options.noDetect {
        "en".to_string()
    } else {
        match options.initialLocale.clone() {
            Some(locale) => locale,
            None => detect_locale_web(storage_key.as_deref()),
        }
    };
    I18nInstance {
        state: Rc::new(RefCell::new(I18nWebState {
            current_locale,
            storage_key,
            listeners: Vec::new(),
            next_listener_id: 1,
        })),
        messages: Rc::new(messages),
    }
}

pub fn createI18n(
    messages: HashMap<Locale, MessageValue>,
    options: CreateI18nWebOptions,
) -> I18nInstance {
    create_i18n(messages, options)
}

impl I18nInstance {
    pub fn notify_all(&self) {
        let locale = self.state.borrow().current_locale.clone();
        let listeners: Vec<Listener> = self
            .state
            .borrow()
            .listeners
            .iter()
            .map(|entry| entry.listener.clone())
            .collect();
        for cb in listeners {
            cb(&locale);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Mutex, MutexGuard, OnceLock};

    fn test_lock() -> MutexGuard<'static, ()> {
        static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
        LOCK.get_or_init(|| Mutex::new(()))
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    struct MemoryStorage {
        items: Mutex<HashMap<String, String>>,
    }

    impl WebStorage for MemoryStorage {
        fn get_item(&self, key: &str) -> Option<String> {
            self.items.lock().unwrap().get(key).cloned()
        }
        fn set_item(&self, key: &str, value: &str) {
            self.items
                .lock()
                .unwrap()
                .insert(key.to_string(), value.to_string());
        }
        fn remove_item(&self, key: &str) {
            self.items.lock().unwrap().remove(key);
        }
    }

    fn messages() -> HashMap<Locale, MessageValue> {
        HashMap::from([
            (
                "en".to_string(),
                json!({"greeting": "Hello {{name}}", "count": "{{n}} items"}),
            ),
            (
                "zh".to_string(),
                json!({"greeting": "你好 {{name}}"}),
            ),
        ])
    }

    #[core::prelude::v1::test]
    fn detects_persists_and_notifies_locale_changes() {
        let _guard = test_lock();
        let storage = Arc::new(MemoryStorage {
            items: Mutex::new(HashMap::from([("app.locale".to_string(), "zh".to_string())])),
        });
        set_web_storage(Some(storage.clone()));
        set_navigator_language(Some("zh-CN".to_string()));
        let i18n = create_i18n(messages(), CreateI18nWebOptions {
            initialLocale: None,
            storageKey: Some("app.locale".to_string()),
            noDetect: false,
        });
        assert_eq!(i18n.get_locale(), "zh");
        let seen = Arc::new(Mutex::new(Vec::<String>::new()));
        let collector = seen.clone();
        let unsubscribe = i18n.subscribe(Arc::new(move |locale| {
            collector.lock().unwrap().push(locale.clone());
        }));
        i18n.set_locale("en");
        assert_eq!(i18n.get_locale(), "en");
        assert!(!storage.items.lock().unwrap().contains_key("app.locale"));
        i18n.set_locale("fr");
        assert_eq!(i18n.get_locale(), "en");
        i18n.set_locale("zh");
        assert_eq!(storage.items.lock().unwrap().get("app.locale").map(String::as_str), Some("zh"));
        assert_eq!(seen.lock().unwrap().as_slice(), ["en", "zh"]);
        assert!(unsubscribe.unsubscribe());
        assert!(!unsubscribe.call());
        i18n.set_locale("en");
        assert_eq!(seen.lock().unwrap().len(), 2);
        set_web_storage(None);
        set_navigator_language(None);
    }

    #[core::prelude::v1::test]
    fn translates_with_fallback_and_params_and_binding() {
        let _guard = test_lock();
        set_web_storage(None);
        set_navigator_language(Some("zh-Hant".to_string()));
        let i18n = create_i18n(messages(), CreateI18nWebOptions::default());
        assert_eq!(i18n.get_locale(), "zh");
        let params = json!({"name": "Kim", "n": 3});
        let object = params.as_object().unwrap();
        assert_eq!(i18n.t("greeting", Some(object)), "你好 Kim");
        assert_eq!(i18n.t("count", Some(object)), "3 items");
        assert_eq!(i18n.t("missing", None), "missing");
        let binding = i18n.use_locale();
        assert_eq!(binding.locale, "zh");
        (binding.set)("en");
        assert_eq!(i18n.get_locale(), "en");
        assert_eq!(i18n.t("greeting", Some(object)), "Hello Kim");
        let snapshot = i18n.get_messages();
        assert!(snapshot.contains_key("zh"));

        set_navigator_language(Some("zh-CN".to_string()));
        let forced_en = create_i18n(messages(), CreateI18nWebOptions {
            initialLocale: Some("zh".to_string()),
            storageKey: None,
            noDetect: true,
        });
        assert_eq!(forced_en.get_locale(), "en");
        let initial = create_i18n(messages(), CreateI18nWebOptions {
            initialLocale: Some("zh".to_string()),
            storageKey: None,
            noDetect: false,
        });
        assert_eq!(initial.get_locale(), "zh");
        set_navigator_language(None);
    }

    #[core::prelude::v1::test]
    fn storage_get_drives_initial_detection_only_for_known_locales() {
        let _guard = test_lock();
        let storage = Arc::new(MemoryStorage {
            items: Mutex::new(HashMap::from([("bad".to_string(), "fr".to_string())])),
        });
        set_web_storage(Some(storage));
        set_navigator_language(None);
        let i18n = create_i18n(messages(), CreateI18nWebOptions {
            initialLocale: None,
            storageKey: Some("bad".to_string()),
            noDetect: false,
        });
        assert_eq!(i18n.get_locale(), "en");
        assert_eq!(web_storage_get_item("bad").as_deref(), Some("fr"));
        set_web_storage(None);
    }
}