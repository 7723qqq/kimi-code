//! Port of `packages/app-core/src/composables/useAppearance.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "packages/app-core/src/composables/useAppearance.ts";
pub const TS_LINES: usize = 131;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorScheme { Light, Dark, System }
impl ColorScheme {
    pub fn as_str(self) -> &'static str { match self { Self::Light => "light", Self::Dark => "dark", Self::System => "system" } }
    pub fn parse(value: &str) -> Option<Self> { match value { "light" => Some(Self::Light), "dark" => Some(Self::Dark), "system" => Some(Self::System), _ => None } }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontScale { Small, Medium, Large, XLarge }
impl FontScale {
    pub fn as_str(self) -> &'static str { match self { Self::Small => "small", Self::Medium => "medium", Self::Large => "large", Self::XLarge => "xlarge" } }
    pub fn parse(value: &str) -> Option<Self> { match value { "small" => Some(Self::Small), "medium" => Some(Self::Medium), "large" => Some(Self::Large), "xlarge" => Some(Self::XLarge), _ => None } }
}

pub const FONT_SCALE_DEFAULT: FontScale = FontScale::Medium;
pub const KEY_COLOR_SCHEME: &str = "kimi-web.color-scheme";
pub const KEY_FONT_SCALE: &str = "kimi-web.font-scale";
pub const KEY_MERMAID_ENABLED: &str = "kimi-web.mermaid-enabled";
pub const LEGACY_KEY_UI_FONT_SIZE: &str = "kimi-web.ui-font-size";
pub const SCHEME_BG_LIGHT: &str = "#ffffff";
pub const SCHEME_BG_DARK: &str = "#121212";

pub trait AppearanceStorage {
    fn get(&self, key: &str) -> Option<String>;
    fn set(&mut self, key: &str, value: &str);
    fn remove(&mut self, key: &str);
}

fn storage_get(storage: &dyn AppearanceStorage, key: &str) -> Option<String> {
    storage.get(key)
}

fn storage_set(storage: &mut dyn AppearanceStorage, key: &str, value: &str) {
    storage.set(key, value);
}

fn storage_remove(storage: &mut dyn AppearanceStorage, key: &str) {
    storage.remove(key);
}

fn is_font_scale(value: &str) -> bool {
    FontScale::parse(value).is_some()
}

pub fn load_color_scheme(storage: &dyn AppearanceStorage) -> ColorScheme {
    storage.get(KEY_COLOR_SCHEME).and_then(|v| ColorScheme::parse(&v)).unwrap_or(ColorScheme::System)
}

pub fn px_to_font_scale(px: f64) -> FontScale {
    if px <= 13.0 { FontScale::Small } else if px <= 15.0 { FontScale::Medium } else if px <= 17.0 { FontScale::Large } else { FontScale::XLarge }
}

pub fn load_font_scale(storage: &mut dyn AppearanceStorage) -> FontScale {
    if let Some(v) = storage.get(KEY_FONT_SCALE) {
        if v == "xxlarge" { return FontScale::XLarge; }
        return FontScale::parse(&v).unwrap_or(FONT_SCALE_DEFAULT);
    }
    let Some(legacy) = storage.get(LEGACY_KEY_UI_FONT_SIZE) else { return FONT_SCALE_DEFAULT; };
    let migrated = legacy.trim().parse::<f64>().ok().filter(|px| px.is_finite()).map(px_to_font_scale).unwrap_or(FONT_SCALE_DEFAULT);
    storage.set(KEY_FONT_SCALE, migrated.as_str());
    storage.remove(LEGACY_KEY_UI_FONT_SIZE);
    migrated
}

pub fn load_mermaid_enabled(storage: &dyn AppearanceStorage) -> bool {
    storage.get(KEY_MERMAID_ENABLED).as_deref() != Some("0")
}

pub trait ThemeMetaHost {
    fn set_dataset_color_scheme(&mut self, scheme: &str);
    fn set_dataset_font_scale(&mut self, scale: &str);
    fn theme_color_meta_count(&self) -> usize;
    fn meta_media(&self, index: usize) -> String;
    fn set_meta_content(&mut self, index: usize, content: &str);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopThemeMetaHost {
    pub color_scheme: String,
    pub font_scale: String,
    pub metas: Vec<(String, String)>,
}

impl ThemeMetaHost for DesktopThemeMetaHost {
    fn set_dataset_color_scheme(&mut self, scheme: &str) {
        self.color_scheme = scheme.to_string();
        let path = crate::apps::desktop::src::main::app::ui_state::default_ui_state_file();
        crate::apps::desktop::src::main::app::ui_state::write_ui_state_patch(
            &[("colorScheme".to_string(), Some(serde_json::json!(scheme)))],
            &path,
        );
    }
    fn set_dataset_font_scale(&mut self, scale: &str) {
        self.font_scale = scale.to_string();
    }
    fn theme_color_meta_count(&self) -> usize {
        self.metas.len()
    }
    fn meta_media(&self, index: usize) -> String {
        self.metas.get(index).map(|(m, _)| m.clone()).unwrap_or_default()
    }
    fn set_meta_content(&mut self, index: usize, content: &str) {
        if let Some(entry) = self.metas.get_mut(index) {
            entry.1 = content.to_string();
        }
    }
}

pub fn apply_color_scheme(scheme: ColorScheme, host: &mut dyn ThemeMetaHost) {
    host.set_dataset_color_scheme(scheme.as_str());
    let count = host.theme_color_meta_count();
    if count == 0 { return; }
    let pinned = match scheme { ColorScheme::Dark => Some(SCHEME_BG_DARK), ColorScheme::Light => Some(SCHEME_BG_LIGHT), ColorScheme::System => None };
    for index in 0..count {
        let media = host.meta_media(index);
        let system_value = if media.contains("dark") { SCHEME_BG_DARK } else { SCHEME_BG_LIGHT };
        host.set_meta_content(index, pinned.unwrap_or(system_value));
    }
}

pub fn apply_font_scale(scale: FontScale, host: &mut dyn ThemeMetaHost) {
    host.set_dataset_font_scale(scale.as_str());
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppearanceState {
    pub color_scheme: ColorScheme,
    pub font_scale: FontScale,
    pub mermaid_enabled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppearanceChange { ColorScheme, FontScale, MermaidEnabled }

pub struct AppearanceController {
    state: AppearanceState,
    pub synced: bool,
}

impl AppearanceController {
    pub fn load(storage: &mut dyn AppearanceStorage) -> Self {
        Self { state: AppearanceState { color_scheme: load_color_scheme(storage), font_scale: load_font_scale(storage), mermaid_enabled: load_mermaid_enabled(storage) }, synced: false }
    }

    pub fn state(&self) -> &AppearanceState { &self.state }

    pub fn start_dom_sync(&mut self, host: &mut dyn ThemeMetaHost) {
        if self.synced { return; }
        self.synced = true;
        apply_color_scheme(self.state.color_scheme, host);
        apply_font_scale(self.state.font_scale, host);
    }

    pub fn set_color_scheme(&mut self, scheme: ColorScheme, storage: &mut dyn AppearanceStorage) {
        self.state.color_scheme = scheme;
        storage.set(KEY_COLOR_SCHEME, scheme.as_str());
    }

    pub fn set_color_scheme_label(&mut self, label: &str, storage: &mut dyn AppearanceStorage) {
        if let Some(scheme) = ColorScheme::parse(label) { self.set_color_scheme(scheme, storage); }
    }

    pub fn set_font_scale(&mut self, scale: FontScale, storage: &mut dyn AppearanceStorage) {
        self.state.font_scale = scale;
        storage.set(KEY_FONT_SCALE, scale.as_str());
    }

    pub fn set_font_scale_label(&mut self, label: &str, storage: &mut dyn AppearanceStorage) {
        if let Some(scale) = FontScale::parse(label) { self.set_font_scale(scale, storage); }
    }

    pub fn set_mermaid_enabled(&mut self, enabled: bool, storage: &mut dyn AppearanceStorage) {
        self.state.mermaid_enabled = enabled;
        storage.set(KEY_MERMAID_ENABLED, if enabled { "1" } else { "0" });
    }
}

pub fn use_appearance(storage: &mut dyn AppearanceStorage) -> AppearanceController { AppearanceController::load(storage) }

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct Storage(HashMap<String, String>);
    impl AppearanceStorage for Storage {
        fn get(&self, key: &str) -> Option<String> { self.0.get(key).cloned() }
        fn set(&mut self, key: &str, value: &str) { self.0.insert(key.into(), value.into()); }
        fn remove(&mut self, key: &str) { self.0.remove(key); }
    }
    struct Host { datasets: Vec<String>, metas: Vec<(String, String)> }
    impl ThemeMetaHost for Host {
        fn set_dataset_color_scheme(&mut self, scheme: &str) { self.datasets.push(format!("scheme:{scheme}")); }
        fn set_dataset_font_scale(&mut self, scale: &str) { self.datasets.push(format!("scale:{scale}")); }
        fn theme_color_meta_count(&self) -> usize { self.metas.len() }
        fn meta_media(&self, index: usize) -> String { self.metas[index].0.clone() }
        fn set_meta_content(&mut self, index: usize, content: &str) { self.metas[index].1 = content.to_string(); }
    }

    #[core::prelude::v1::test]
    fn migrates_preferences_and_syncs_dom() {
        let mut storage = Storage(HashMap::from([(LEGACY_KEY_UI_FONT_SIZE.into(), "18".into())]));
        let mut app = use_appearance(&mut storage);
        assert_eq!(app.state().font_scale, FontScale::XLarge);
        assert_eq!(storage.0.get(KEY_FONT_SCALE).map(String::as_str), Some("xlarge"));
        assert!(!storage.0.contains_key(LEGACY_KEY_UI_FONT_SIZE));
        assert_eq!(app.state().color_scheme, ColorScheme::System);
        assert!(app.state().mermaid_enabled);
        app.set_color_scheme_label("dark", &mut storage);
        app.set_font_scale_label("bogus", &mut storage);
        app.set_mermaid_enabled(false, &mut storage);
        assert_eq!(app.state().font_scale, FontScale::XLarge);
        assert_eq!(storage.0.get(KEY_MERMAID_ENABLED).map(String::as_str), Some("0"));
        let mut host = Host { datasets: vec![], metas: vec![("(prefers-color-scheme: dark)".into(), String::new()), ("".into(), String::new())] };
        app.start_dom_sync(&mut host);
        assert_eq!(host.datasets, vec!["scheme:dark", "scale:xlarge"]);
        assert_eq!(host.metas[0].1, SCHEME_BG_DARK);
        assert_eq!(host.metas[1].1, SCHEME_BG_DARK);
        let mut storage2 = Storage(HashMap::from([(KEY_FONT_SCALE.into(), "xxlarge".into())]));
        assert_eq!(load_font_scale(&mut storage2), FontScale::XLarge);
        assert_eq!(px_to_font_scale(13.0), FontScale::Small);
        assert_eq!(px_to_font_scale(15.0), FontScale::Medium);
        assert_eq!(px_to_font_scale(17.0), FontScale::Large);
    }
}