//! Port of `packages/app-components/src/settings/FontSettingsRow.vue` (144 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::composables::use_font_prefs::{
    font_follows, FontMode, FontPrefs, FontPrefsMap, FontTarget,
};
use crate::packages::app_core::src::lib::font_metadata::{fontMetadataText, FontMetadata};
use crate::packages::app_components::src::settings::font_settings_labels::font_family_label;
use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/settings/FontSettingsRow.vue";
pub const TS_LINES: usize = 144;

pub const TS_FUNCTIONS: &[&str] = &[
    "summaryTextWidth",
    "summaryText",
    "onClick",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn format_summary(names: &[String], size_px: Option<u32>, fallback: &str) -> String {
    let suffix = size_px.map(|s| format!(" · {s}px")).unwrap_or_default();
    if names.is_empty() {
        format!("{fallback}{suffix}")
    } else {
        format!("{}{suffix}", names.join(", "))
    }
}

pub fn font_settings_row_el(label: &str, summary: &str, th: Theme) -> Div {
    div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .px(px(10.))
        .py(px(8.))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .text_size(px(12.))
        .child(div().text_color(th.text).child(label.to_string()))
        .child(div().text_size(px(11.)).text_color(th.faint).truncate().child(summary.to_string()))
}

pub trait FontSettingsRowHost {
    fn font_prefs(&self) -> FontPrefsMap;
    fn font_metadata(&self, family: &str) -> Option<FontMetadata>;
    fn measure_text(&mut self, text: &str) -> Option<f64>;
}

pub struct DesktopFontSettingsRowHost<'a> {
    pub prefs: &'a crate::packages::app_core::src::composables::use_font_prefs::FontPrefsController,
    pub metadata: &'a crate::packages::app_client::src::composables::useFontMetadata::FontMetadataQueue,
    pub window: &'a mut Window,
}

impl FontSettingsRowHost for DesktopFontSettingsRowHost<'_> {
    fn font_prefs(&self) -> FontPrefsMap { self.prefs.font_prefs().clone() }
    fn font_metadata(&self, family: &str) -> Option<FontMetadata> { self.metadata.entry(family).and_then(|entry| entry.metadata.clone()) }
    fn measure_text(&mut self, text: &str) -> Option<f64> {
        let style = self.window.text_style();
        let font_size = style.font_size.to_pixels(self.window.rem_size());
        let text = text.replace(['\r', '\n'], " ");
        let line = self.window.text_system().shape_line(text.clone().into(), font_size, &[style.to_run(text.len())], None);
        Some(f32::from(line.width()) as f64)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FontSettingsRowEvent {
    Open { target: FontTarget },
}

#[derive(Clone, Debug, PartialEq)]
pub struct FontSettingsRowState {
    pub target: FontTarget,
    pub locale: Locale,
    pub prefs: FontPrefs,
    pub summary_width: f64,
    pub row_ref_connected: bool,
    pub observer_active: bool,
    pub events: Vec<FontSettingsRowEvent>,
    pub disposed: bool,
}

impl FontSettingsRowState {
    pub fn new(target: FontTarget, locale: Locale) -> Self {
        Self {
            target,
            locale,
            prefs: FontPrefs::default(),
            summary_width: 0.0,
            row_ref_connected: true,
            observer_active: false,
            events: Vec::new(),
            disposed: false,
        }
    }

    pub fn sync(&mut self, host: &dyn FontSettingsRowHost) {
        self.prefs = host.font_prefs().get(self.target).clone();
    }

    pub fn follow_label(&self) -> String {
        let key = if font_follows(self.target) == Some(FontTarget::Code) {
            "settings.fontFollowCode"
        } else {
            "settings.fontFollowUi"
        };
        t(self.locale, key).to_string()
    }

    pub fn display_family(&self, host: &dyn FontSettingsRowHost, family: &str) -> String {
        let metadata_text = host
            .font_metadata(family)
            .map(|metadata| fontMetadataText(Some(&metadata), self.locale.as_str(), "name"))
            .filter(|text| !text.is_empty());
        font_family_label(family, metadata_text.as_deref(), |key| {
            t(self.locale, key).to_string()
        })
    }

    pub fn summary_text(&mut self, host: &mut dyn FontSettingsRowHost) -> String {
        let suffix = self
            .prefs
            .size
            .map(|size| format!(" · {size}px"))
            .unwrap_or_default();
        if self.prefs.mode == FontMode::Same {
            return format!("{}{suffix}", self.follow_label());
        }
        let families = self.prefs.families.clone();
        let names: Vec<String> = families
            .iter()
            .map(|family| self.display_family(host, family))
            .collect();
        if self.prefs.mode != FontMode::Custom || names.is_empty() {
            let key = if self.prefs.mode == FontMode::Kimi {
                "settings.fontKimiDefault"
            } else {
                "settings.fontSystemDefault"
            };
            return format!("{}{suffix}", t(self.locale, key));
        }
        if names.len() <= 1 || self.summary_width <= 0.0 {
            return format!("{}{suffix}", names.join(", "));
        }
        let width = self.summary_width;
        for shown in (1..=names.len()).rev() {
            let hidden = names.len() - shown;
            let mut text = names[..shown].join(", ");
            if hidden > 0 {
                text.push_str(&format!(" +{hidden}"));
            }
            text.push_str(&suffix);
            let measured = host.measure_text(&text).unwrap_or(0.0);
            if measured <= width {
                return text;
            }
        }
        format!("+{}{suffix}", names.len())
    }

    pub fn on_mounted(&mut self, host: &dyn FontSettingsRowHost) {
        self.sync(host);
        self.observer_active = true;
    }

    pub fn set_summary_width(&mut self, width: f64) {
        self.summary_width = width.max(0.0);
    }

    pub fn on_unmounted(&mut self) {
        self.observer_active = false;
        self.disposed = true;
    }

    pub fn on_click(&mut self) -> bool {
        if !self.row_ref_connected {
            return false;
        }
        self.events
            .push(FontSettingsRowEvent::Open { target: self.target });
        true
    }

    pub fn summary_text_width(&self, text: &str, px_per_char: f64) -> f64 {
        text.chars().count() as f64 * px_per_char.max(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct Host {
        prefs: FontPrefsMap,
        metadata: HashMap<String, FontMetadata>,
        char_width: f64,
    }

    impl FontSettingsRowHost for Host {
        fn font_prefs(&self) -> FontPrefsMap {
            self.prefs.clone()
        }
        fn font_metadata(&self, family: &str) -> Option<FontMetadata> {
            self.metadata.get(family).cloned()
        }
        fn measure_text(&mut self, text: &str) -> Option<f64> {
            Some(text.chars().count() as f64 * self.char_width)
        }
    }

    #[core::prelude::v1::test]
    fn formats_font_summary_with_optional_pixel_size() {
        assert_eq!(format_summary(&[], Some(14), "System"), "System · 14px");
        assert_eq!(
            format_summary(&["Inter".into(), "PingFang".into()], None, "System"),
            "Inter, PingFang"
        );
    }

    #[core::prelude::v1::test]
    fn computes_summary_for_each_mode_and_truncates_by_measured_width() {
        let mut prefs = FontPrefsMap::default();
        prefs.terminal.size = Some(13);
        let mut host = Host { prefs: prefs.clone(), metadata: HashMap::new(), char_width: 5.0 };
        let mut state = FontSettingsRowState::new(FontTarget::Terminal, Locale::En);
        state.on_mounted(&host);
        assert_eq!(state.summary_text(&mut host), format!("{}{}", state.follow_label(), " · 13px"));
        assert_eq!(state.summary_text(&mut host).chars().count() > 0, true);

        prefs.set(
            FontTarget::Terminal,
            FontPrefs { mode: FontMode::Custom, families: vec!["Inter".into()], size: None },
        );
        host.prefs = prefs.clone();
        state.sync(&host);
        assert_eq!(state.summary_text(&mut host), "Inter");

        prefs.set(
            FontTarget::Terminal,
            FontPrefs {
                mode: FontMode::Custom,
                families: vec!["Inter".into(), "PingFang SC".into(), "JetBrains Mono".into()],
                size: Some(12),
            },
        );
        host.prefs = prefs.clone();
        state.sync(&host);
        state.set_summary_width(300.0);
        let full = "Inter, PingFang SC, JetBrains Mono · 12px";
        assert_eq!(state.summary_text(&mut host), full);
        state.set_summary_width(100.0);
        assert_eq!(state.summary_text(&mut host), "Inter +2 · 12px");
        state.set_summary_width(5.0);
        assert_eq!(state.summary_text(&mut host), "+3 · 12px");

        prefs.set(
            FontTarget::Terminal,
            FontPrefs { mode: FontMode::Kimi, families: Vec::new(), size: None },
        );
        host.prefs = prefs.clone();
        state.sync(&host);
        assert_eq!(state.summary_text(&mut host), t(Locale::En, "settings.fontKimiDefault"));

        assert!(state.on_click());
        assert_eq!(state.events.last(), Some(&FontSettingsRowEvent::Open { target: FontTarget::Terminal }));
        state.row_ref_connected = false;
        assert!(!state.on_click());
        state.on_unmounted();
        assert!(state.disposed && !state.observer_active);
    }
}
