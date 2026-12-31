//! Port of `packages/app-components/src/SessionEmojiPicker.vue` (216 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::lib::emojiData::{
    push_recent_emoji, search_emojis, EmojiEntry, EmojiGroup, EMOJI_ENTRIES,
};
use crate::packages::app_core::src::lib::safe_storage::StringStorage;
use crate::packages::app_core::src::lib::storage::{
    follow_ui_preferences, load_recent_emojis, save_recent_emojis,
};
use crate::packages::app_core::src::lib::ui_preferences::UI_PREF_KEY_SIDEBAR_RECENT_EMOJIS;
use crate::packages::app_i18n::src::i18n::Locale;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/SessionEmojiPicker.vue";
pub const TS_LINES: usize = 216;

pub const TS_FUNCTIONS: &[&str] = &[
    "onPick",
    "onEnter",
    "pickRandom",
    "grouped",
    "searching",
    "results",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const RANDOM_POOL: &[&str] = &[
    "⏳", "⚠️", "🐛", "✨", "🔥", "🚀", "🎯", "🧪",
    "📝", "🔍", "🛠️", "💡", "📦", "🎨", "🔒", "📈",
    "🧹", "🚧", "✅", "❓", "🌙", "☕", "🐳", "🗂️",
    "📊", "🤖", "🧩", "⚙️", "🌱", "📌", "💥", "🕐",
];

pub fn is_searching(query: &str) -> bool {
    !query.trim().is_empty()
}

pub fn session_emoji_picker_el(emojis: &[&str], th: Theme) -> Div {
    let mut grid = div()
        .rounded(px(10.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.bg)
        .p(px(8.))
        .flex()
        .flex_row()
        .flex_wrap()
        .gap(px(4.));
    for emoji in emojis {
        grid = grid.child(
            div()
                .w(px(28.))
                .h(px(28.))
                .rounded(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(15.))
                .child((*emoji).to_string()),
        );
    }
    grid
}

pub fn pick_random_avoiding_current(current: Option<&str>, seed: usize) -> &'static str {
    let len = RANDOM_POOL.len();
    let mut idx = seed % len;
    if current == Some(RANDOM_POOL[idx]) {
        idx = (idx + 1) % len;
    }
    RANDOM_POOL[idx]
}

pub fn group_label_key(group: EmojiGroup) -> &'static str {
    match group {
        EmojiGroup::Faces => "sidebar.emojiGroupFaces",
        EmojiGroup::Nature => "sidebar.emojiGroupNature",
        EmojiGroup::Food => "sidebar.emojiGroupFood",
        EmojiGroup::Activity => "sidebar.emojiGroupActivity",
        EmojiGroup::Objects => "sidebar.emojiGroupObjects",
        EmojiGroup::Symbols => "sidebar.emojiGroupSymbols",
    }
}

pub fn grouped_emojis() -> Vec<(EmojiGroup, &'static str, Vec<&'static str>)> {
    EmojiGroup::ALL
        .iter()
        .map(|group| {
            let emojis = EMOJI_ENTRIES
                .iter()
                .filter(|entry| entry.group == *group)
                .map(|entry: &EmojiEntry| entry.emoji)
                .collect();
            (*group, group_label_key(*group), emojis)
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionEmojiPickerEvent {
    Pick { emoji: Option<String>, method: Option<&'static str> },
}

#[derive(Clone, Debug)]
pub struct SessionEmojiPickerState {
    pub current: Option<String>,
    pub removable: bool,
    pub recents: Vec<String>,
    pub query: String,
    pub focus_requested: bool,
    pub events: Vec<SessionEmojiPickerEvent>,
    pub locale: Locale,
}

impl Default for SessionEmojiPickerState {
    fn default() -> Self {
        Self {
            current: None,
            removable: true,
            recents: Vec::new(),
            query: String::new(),
            focus_requested: false,
            events: Vec::new(),
            locale: Locale::En,
        }
    }
}

impl SessionEmojiPickerState {
    pub fn new(
        storage: &dyn StringStorage,
        current: Option<String>,
        removable: bool,
        locale: Locale,
    ) -> Self {
        Self {
            current,
            removable,
            recents: load_recent_emojis(storage, None),
            query: String::new(),
            focus_requested: false,
            events: Vec::new(),
            locale,
        }
    }

    pub fn follow_ui_preferences(
        &mut self,
        storage: &dyn StringStorage,
        changed_keys: &[String],
    ) -> bool {
        let applied = follow_ui_preferences(
            changed_keys,
            &[UI_PREF_KEY_SIDEBAR_RECENT_EMOJIS],
            || {},
        );
        if applied {
            self.recents = load_recent_emojis(storage, None);
        }
        applied
    }

    pub fn on_mounted(&mut self) {
        self.focus_requested = true;
    }

    pub fn searching(&self) -> bool {
        is_searching(&self.query)
    }

    pub fn results(&self) -> Vec<String> {
        search_emojis(&self.query, None)
    }

    pub fn on_pick(
        &mut self,
        emoji: &str,
        method: Option<&'static str>,
        mut storage: Option<&mut dyn StringStorage>,
    ) {
        self.recents = push_recent_emoji(&self.recents, emoji, None);
        if let Some(storage) = storage.as_deref_mut() {
            save_recent_emojis(storage, None, &self.recents);
        }
        self.events.push(SessionEmojiPickerEvent::Pick {
            emoji: Some(emoji.to_string()),
            method,
        });
    }

    pub fn remove(
        &mut self,
        mut storage: Option<&mut dyn StringStorage>,
    ) -> bool {
        if !self.removable {
            return false;
        }
        let _ = storage.as_deref_mut();
        self.events.push(SessionEmojiPickerEvent::Pick {
            emoji: None,
            method: None,
        });
        true
    }

    pub fn on_enter(
        &mut self,
        is_ime_key: bool,
        storage: Option<&mut dyn StringStorage>,
    ) -> Option<String> {
        if is_ime_key {
            return None;
        }
        let first = self.results().into_iter().next();
        if self.searching() {
            if let Some(emoji) = first {
                self.on_pick(&emoji, None, storage);
                return Some(emoji);
            }
        }
        None
    }

    pub fn pick_random(
        &mut self,
        choice: usize,
        storage: Option<&mut dyn StringStorage>,
    ) -> String {
        let emoji = pick_random_avoiding_current(self.current.as_deref(), choice);
        self.on_pick(emoji, Some("random"), storage);
        emoji.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[derive(Default)]
    struct MemStorage(HashMap<String, String>);
    impl StringStorage for MemStorage {
        fn get_item(&self, key: &str) -> Result<Option<String>, ()> {
            Ok(self.0.get(key).cloned())
        }
        fn set_item(&mut self, key: &str, value: &str) -> Result<(), ()> {
            self.0.insert(key.to_string(), value.to_string());
            Ok(())
        }
        fn remove_item(&mut self, key: &str) -> Result<(), ()> {
            self.0.remove(key);
            Ok(())
        }
    }

    #[core::prelude::v1::test]
    fn detects_search_query_and_avoids_repeating_current_emoji() {
        assert!(!is_searching("  "));
        assert!(is_searching("fire"));
        assert_ne!(pick_random_avoiding_current(Some(RANDOM_POOL[0]), 0), RANDOM_POOL[0]);
        let grouped = grouped_emojis();
        assert_eq!(grouped.len(), 6);
        assert_eq!(grouped[0].1, "sidebar.emojiGroupFaces");
        assert_eq!(grouped.iter().map(|g| g.2.len()).sum::<usize>(), EMOJI_ENTRIES.len());
    }

    #[core::prelude::v1::test]
    fn picks_saves_recents_and_handles_enter_and_random() {
        let mut storage = MemStorage::default();
        let mut s = SessionEmojiPickerState::new(&storage, Some("🚀".into()), true, Locale::En);
        s.on_mounted();
        assert!(s.focus_requested);
        s.query = "  laugh ".into();
        assert!(s.searching());
        assert!(!s.results().is_empty());
        let first = s.on_enter(false, Some(&mut storage)).unwrap();
        assert_eq!(s.recents[0], first);
        assert!(storage.0.values().any(|v| v.contains(&first)));
        assert!(matches!(s.events.last(), Some(SessionEmojiPickerEvent::Pick { method: None, .. })));

        let random = s.pick_random(0, Some(&mut storage));
        assert_ne!(random, "🚀");
        assert_eq!(s.recents[0], random);
        assert!(matches!(s.events.last(), Some(SessionEmojiPickerEvent::Pick { method: Some("random"), .. })));

        let before = s.events.len();
        assert!(s.on_enter(true, None).is_none());
        assert_eq!(s.events.len(), before);
        assert!(s.remove(None));
        assert_eq!(s.events.last(), Some(&SessionEmojiPickerEvent::Pick { emoji: None, method: None }));

        let changed = vec![UI_PREF_KEY_SIDEBAR_RECENT_EMOJIS.to_string()];
        assert!(s.follow_ui_preferences(&storage, &changed));
        assert_eq!(s.recents[0], random);
        assert!(!s.follow_ui_preferences(&storage, &["other".to_string()]));
    }
}
