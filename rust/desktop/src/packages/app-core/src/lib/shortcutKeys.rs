//! Port of packages/app-core/src/lib/shortcutKeys.ts.
#![allow(non_snake_case, non_upper_case_globals, dead_code, unused_imports, unused_variables)]

#[derive(Clone, Debug)]
pub enum ShortcutKeys {
    Single(String),
    List(Vec<String>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShortcutKeyCap {
    pub name: String,
    pub text: String,
    pub icon: Option<String>,
    pub spokenKey: Option<String>,
}

#[derive(Clone, Copy)]
struct KeySpec {
    text: &'static str,
    icon: Option<&'static str>,
    spoken_key: Option<&'static str>,
}

const MODIFIER_ORDER: [&str; 4] = ["ctrl", "alt", "shift", "mod"];

fn apple_modifier(name: &str) -> Option<KeySpec> {
    match name {
        "mod" => Some(KeySpec { text: "⌘", icon: Some("key-command"), spoken_key: Some("shortcuts.keys.command") }),
        "ctrl" => Some(KeySpec { text: "⌃", icon: Some("key-control"), spoken_key: Some("shortcuts.keys.control") }),
        "alt" => Some(KeySpec { text: "⌥", icon: Some("key-option"), spoken_key: Some("shortcuts.keys.option") }),
        "shift" => Some(KeySpec { text: "⇧", icon: Some("key-shift"), spoken_key: Some("shortcuts.keys.shift") }),
        _ => None,
    }
}

fn other_modifier(name: &str) -> Option<KeySpec> {
    match name {
        "mod" | "ctrl" => Some(KeySpec { text: "Ctrl", icon: None, spoken_key: None }),
        "alt" => Some(KeySpec { text: "Alt", icon: None, spoken_key: None }),
        "shift" => Some(KeySpec { text: "Shift", icon: None, spoken_key: None }),
        _ => None,
    }
}

fn key_spec(name: &str) -> Option<KeySpec> {
    let spec = |text, icon, spoken_key| KeySpec { text, icon, spoken_key };
    match name {
        "enter" => Some(spec("↵", Some("key-enter"), Some("shortcuts.keys.enter"))),
        "tab" => Some(spec("⇥", Some("key-tab"), Some("shortcuts.keys.tab"))),
        "backspace" => Some(spec("⌫", Some("key-backspace"), Some("shortcuts.keys.backspace"))),
        "plus" => Some(spec("+", Some("key-plus"), Some("shortcuts.keys.plus"))),
        "arrowup" => Some(spec("↑", Some("key-arrow-up"), Some("shortcuts.keys.arrowUp"))),
        "arrowdown" => Some(spec("↓", Some("key-arrow-down"), Some("shortcuts.keys.arrowDown"))),
        "arrowleft" => Some(spec("←", Some("key-arrow-left"), Some("shortcuts.keys.arrowLeft"))),
        "arrowright" => Some(spec("→", Some("key-arrow-right"), Some("shortcuts.keys.arrowRight"))),
        "escape" => Some(spec("Esc", None, None)),
        "space" => Some(spec("Space", None, None)),
        "delete" => Some(spec("Del", None, None)),
        "insert" => Some(spec("Ins", None, None)),
        "home" => Some(spec("Home", None, None)),
        "end" => Some(spec("End", None, None)),
        "pageup" => Some(spec("PgUp", None, None)),
        "pagedown" => Some(spec("PgDn", None, None)),
        _ => None,
    }
}

pub fn isApplePlatform() -> bool {
    std::env::consts::OS == "macos"
}

pub fn bindingKeyNames(binding: &str) -> Vec<String> {
    let tokens: Vec<&str> = binding.split('+').filter(|t| !t.is_empty()).collect();
    let keys: Vec<&str> = tokens
        .iter()
        .copied()
        .filter(|t| !MODIFIER_ORDER.contains(t))
        .collect();
    if keys.len() != 1 {
        return Vec::new();
    }
    let mut out: Vec<String> = MODIFIER_ORDER
        .iter()
        .filter(|m| tokens.contains(*m))
        .map(|m| (*m).to_string())
        .collect();
    out.push(keys[0].to_string());
    out
}

pub fn shortcutKeyNames(keys: &ShortcutKeys) -> Vec<String> {
    match keys {
        ShortcutKeys::Single(binding) => bindingKeyNames(binding),
        ShortcutKeys::List(list) => list.clone(),
    }
}

pub fn formatShortcutKey(name: &str, apple: bool) -> ShortcutKeyCap {
    let spec = if apple {
        apple_modifier(name)
    } else {
        other_modifier(name)
    }
    .or_else(|| key_spec(name));
    if let Some(s) = spec {
        return ShortcutKeyCap {
            name: name.to_string(),
            text: s.text.to_string(),
            icon: s.icon.map(str::to_string),
            spokenKey: s.spoken_key.map(str::to_string),
        };
    }
    let text = if name.chars().count() == 1 {
        name.to_uppercase()
    } else {
        name.to_string()
    };
    ShortcutKeyCap {
        name: name.to_string(),
        text,
        icon: None,
        spokenKey: None,
    }
}

pub fn formatShortcutKeys(keys: &ShortcutKeys, apple: bool) -> Vec<ShortcutKeyCap> {
    shortcutKeyNames(keys)
        .iter()
        .map(|name| formatShortcutKey(name, apple))
        .collect()
}

pub fn formatShortcutText(keys: &ShortcutKeys, apple: bool) -> Vec<String> {
    formatShortcutKeys(keys, apple)
        .into_iter()
        .map(|cap| cap.text)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn formats_bindings() {
        assert_eq!(bindingKeyNames("shift+ctrl+k"), vec!["ctrl", "shift", "k"]);
        assert!(bindingKeyNames("ctrl+shift").is_empty());
        let caps = formatShortcutKeys(&ShortcutKeys::Single("mod+enter".into()), true);
        assert_eq!(caps[0].text, "⌘");
        assert_eq!(caps[1].text, "↵");
        let caps = formatShortcutKeys(&ShortcutKeys::List(vec!["mod".into(), "k".into()]), false);
        assert_eq!(caps[0].text, "Ctrl");
        assert_eq!(caps[1].text, "K");
    }
}