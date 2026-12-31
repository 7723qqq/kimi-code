//! Port of `packages/app-ui/src/components/ui/Kbd.vue` (83 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;
use crate::packages::app_core::src::lib::shortcut_keys::{
    formatShortcutKeys, shortcutKeyNames, ShortcutKeys,
};

pub const TS_SOURCE: &str = "packages/app-ui/src/components/ui/Kbd.vue";
pub const TS_LINES: usize = 83;

pub const TS_FUNCTIONS: &[&str] = &["displays"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeyDisplay {
    pub id: String,
    pub text: String,
    pub icon: String,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Props {
    pub keys: Value,
    pub variant: String,
    pub literal: bool,
}

pub fn shortcut_keys_from_value(value: &Value) -> ShortcutKeys {
    if let Some(text) = value.as_str() {
        return ShortcutKeys::Single(text.to_string());
    }
    if let Some(items) = value.as_array() {
        return ShortcutKeys::List(
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect(),
        );
    }
    ShortcutKeys::List(Vec::new())
}

pub fn kbd_displays(
    keys: &ShortcutKeys,
    literal: bool,
    apple: bool,
    translate: &dyn Fn(&str) -> String,
) -> Vec<KeyDisplay> {
    if literal {
        return shortcutKeyNames(keys)
            .into_iter()
            .map(|raw| KeyDisplay { id: raw.clone(), text: raw, icon: String::new(), name: String::new() })
            .collect();
    }
    formatShortcutKeys(keys, apple)
        .into_iter()
        .map(|cap| KeyDisplay {
            id: cap.name,
            text: cap.text,
            icon: cap.icon.unwrap_or_default(),
            name: cap.spokenKey.map(|key| translate(&key)).unwrap_or_default(),
        })
        .collect()
}

impl Props {
    pub fn classes(&self) -> String {
        if self.variant == "button" {
            "ui-kbd ui-kbd--button".to_string()
        } else {
            "ui-kbd".to_string()
        }
    }

    pub fn key_class(&self, display: &KeyDisplay) -> String {
        let mut classes = vec!["ui-kbd__key".to_string()];
        if !display.icon.is_empty() {
            classes.push("ui-kbd__key--icon".to_string());
        }
        if display.icon == "key-backspace" {
            classes.push("ui-kbd__key--wide".to_string());
        }
        classes.join(" ")
    }

    pub fn displays(&self, apple: bool, translate: &dyn Fn(&str) -> String) -> Vec<KeyDisplay> {
        let keys = shortcut_keys_from_value(&self.keys);
        kbd_displays(&keys, self.literal, apple, translate)
    }

    pub fn kbd_el(&self, displays: &[KeyDisplay]) -> Option<AnyElement> {
        if displays.is_empty() {
            return None;
        }
        let mut container = div();
        for display in displays {
            container = container.child(
                div()
                    .id(format!("kbd-{}", display.id))
                    .child(if display.icon.is_empty() {
                        display.text.clone()
                    } else {
                        display.name.clone()
                    }),
            );
        }
        Some(container.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[core::prelude::v1::test]
    fn formats_shortcut_displays_with_translated_spoken_names() {
        let props = Props { keys: json!(["mod", "k"]), variant: "button".into(), literal: false };
        let displays = props.displays(false, &|key| format!("T:{key}"));
        assert_eq!(displays.len(), 2);
        assert_eq!(displays[0].text, "Ctrl");
        assert_eq!(displays[0].name, "");
        assert_eq!(displays[1].id, "k");
        assert_eq!(displays[1].text, "K");
        assert_eq!(props.classes(), "ui-kbd ui-kbd--button");
        let apple = kbd_displays(&ShortcutKeys::Single("mod+enter".into()), false, true, &|_| "spoken".into());
        assert_eq!(apple[0].icon, "key-command");
        assert_eq!(apple[0].name, "spoken");
        assert_eq!(apple[1].icon, "key-enter");
    }

    #[core::prelude::v1::test]
    fn literal_mode_uses_raw_key_names_and_key_classes() {
        let props = Props { keys: json!("ctrl+shift+k"), variant: String::new(), literal: true };
        let displays = props.displays(true, &|_| panic!("literal must not translate"));
        assert_eq!(displays.iter().map(|d| d.id.as_str()).collect::<Vec<_>>(), vec!["ctrl", "shift", "k"]);
        assert_eq!(displays[0].text, "ctrl");
        let backspace = KeyDisplay { id: "backspace".into(), text: String::new(), icon: "key-backspace".into(), name: String::new() };
        assert_eq!(props.key_class(&backspace), "ui-kbd__key ui-kbd__key--icon ui-kbd__key--wide");
        assert!(Props { keys: json!([]), ..Props::default() }.kbd_el(&[]).is_none());
    }
}
