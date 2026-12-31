//! Port of `packages/app-components/src/settings/FontOptionPreview.vue` (91 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_core::src::lib::bundled_fonts::{get_bundled_font, BundledFont};
use crate::packages::app_core::src::lib::font_metadata::{fontMetadataText, FontMetadata};
use crate::packages::app_i18n::src::i18n::Locale;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/settings/FontOptionPreview.vue";
pub const TS_LINES: usize = 91;

pub const TS_FUNCTIONS: &[&str] = &[
    "showsOriginalFamilyName",
    "name",
    "sample",
    "sampleStyle",
    "onMounted",
    "onUnmounted",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const DEFAULT_SAMPLE_TEXT: &str = "The Dark Side of the Moon 江月何年初照人 3.1415926";

pub fn shows_original_family_name(name: &str, family: &str, bundled: bool, has_label: bool) -> bool {
    name != family && !bundled && !has_label
}

pub fn font_option_preview_el(name: &str, sample: &str, th: Theme) -> Div {
    let family: String = name.chars().filter(|ch| *ch != '"' && *ch != '\\').collect();
    let label = get_bundled_font(name).map(|font| font.label).unwrap_or(name);
    div().flex().flex_wrap().items_center().gap(px(4.)).min_w_0().w_full()
        .child(div().flex_none().text_size(px(12.)).text_color(th.text).child(label.to_string()))
        .child(div().flex_1().min_w(px(80.)).font_family(family).text_size(px(12.)).text_color(th.muted).text_right().truncate().child(sample.to_string()))
}

pub trait FontOptionPreviewHost {
    fn font_metadata(&self, family: &str) -> Option<FontMetadata>;
    fn load_bundled_font(&mut self, family: &str);
    fn preview_font_metadata(&mut self, family: &str);
    fn release_font_metadata(&mut self, family: &str);
}

pub struct DesktopFontOptionPreviewHost<'a> {
    pub metadata: &'a mut crate::packages::app_client::src::composables::useFontMetadata::FontMetadataQueue,
    pub metadata_host: &'a mut dyn crate::packages::app_client::src::composables::useFontMetadata::FontMetadataHost,
    pub load_font: &'a mut dyn FnMut(&str),
}

impl FontOptionPreviewHost for DesktopFontOptionPreviewHost<'_> {
    fn font_metadata(&self, family: &str) -> Option<FontMetadata> { self.metadata.entry(family).and_then(|entry| entry.metadata.clone()) }
    fn load_bundled_font(&mut self, family: &str) { (self.load_font)(family); }
    fn preview_font_metadata(&mut self, family: &str) { self.metadata.preview_font_metadata(self.metadata_host, family); }
    fn release_font_metadata(&mut self, family: &str) { self.metadata.release_font_metadata(family); }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FontOptionPreviewState {
    pub family: String,
    pub label: String,
    pub locale: Locale,
    pub host_visible: bool,
    pub observer_active: bool,
    pub intersection_supported: bool,
    pub released: bool,
}

impl FontOptionPreviewState {
    pub fn new(family: &str, label: Option<&str>, locale: Locale) -> Self {
        Self {
            family: family.to_string(),
            label: label.unwrap_or("").to_string(),
            locale,
            host_visible: true,
            observer_active: false,
            intersection_supported: true,
            released: false,
        }
    }

    pub fn sync_props(&mut self, family: &str, label: Option<&str>, locale: Locale) {
        self.family = family.to_string();
        self.label = label.unwrap_or("").to_string();
        self.locale = locale;
    }

    pub fn metadata(&self, host: &dyn FontOptionPreviewHost) -> Option<FontMetadata> {
        host.font_metadata(&self.family)
    }

    pub fn bundled(&self) -> Option<&'static BundledFont> {
        get_bundled_font(&self.family)
    }

    pub fn name(&self, host: &dyn FontOptionPreviewHost) -> String {
        if !self.label.is_empty() {
            return self.label.clone();
        }
        if let Some(bundled) = self.bundled() {
            return bundled.label.to_string();
        }
        let metadata = self.metadata(host);
        let text = fontMetadataText(metadata.as_ref(), self.locale.as_str(), "name");
        if !text.is_empty() {
            return text;
        }
        self.family.clone()
    }

    pub fn sample(&self, host: &dyn FontOptionPreviewHost) -> String {
        let metadata = self.metadata(host);
        let text = fontMetadataText(metadata.as_ref(), self.locale.as_str(), "sample");
        if text.is_empty() {
            DEFAULT_SAMPLE_TEXT.to_string()
        } else {
            text
        }
    }

    pub fn sample_style(&self) -> String {
        let sanitized: String = self
            .family
            .chars()
            .filter(|ch| *ch != '"' && *ch != '\\')
            .collect();
        format!("{}, \"Adobe Blank 2\"", crate::packages::app_core::src::composables::use_font_prefs::quote_font_family(&sanitized))
    }

    pub fn on_mounted(&mut self, host: &mut dyn FontOptionPreviewHost) {
        let family = self.family.clone();
        host.load_bundled_font(&family);
        if !self.host_visible {
            return;
        }
        if !self.intersection_supported {
            host.preview_font_metadata(&family);
            return;
        }
        self.observer_active = true;
        self.released = false;
    }

    pub fn on_intersection(
        &mut self,
        host: &mut dyn FontOptionPreviewHost,
        intersecting: bool,
    ) {
        let family = self.family.clone();
        if intersecting {
            host.preview_font_metadata(&family);
            self.released = false;
        } else {
            host.release_font_metadata(&family);
            self.released = true;
        }
    }

    pub fn on_unmounted(&mut self, host: &mut dyn FontOptionPreviewHost) {
        self.observer_active = false;
        let family = self.family.clone();
        host.release_font_metadata(&family);
        self.released = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::lib::font_metadata::FontNameRecord;
    use std::collections::HashMap;

    #[derive(Default)]
    struct Host {
        metadata: HashMap<String, FontMetadata>,
        loaded: Vec<String>,
        previews: Vec<String>,
        releases: Vec<String>,
    }

    impl FontOptionPreviewHost for Host {
        fn font_metadata(&self, family: &str) -> Option<FontMetadata> {
            self.metadata.get(family).cloned()
        }
        fn load_bundled_font(&mut self, family: &str) {
            self.loaded.push(family.to_string());
        }
        fn preview_font_metadata(&mut self, family: &str) {
            self.previews.push(family.to_string());
        }
        fn release_font_metadata(&mut self, family: &str) {
            self.releases.push(family.to_string());
        }
    }

    #[core::prelude::v1::test]
    fn shows_original_family_only_when_localized_and_not_bundled() {
        assert!(shows_original_family_name("苹方", "PingFang SC", false, false));
        assert!(!shows_original_family_name("Inter", "Inter", false, false));
        assert!(!shows_original_family_name("苹方", "PingFang SC", true, false));
        assert!(!shows_original_family_name("苹方", "PingFang SC", false, true));
    }

    #[core::prelude::v1::test]
    fn resolves_name_sample_style_and_observes_visibility() {
        let mut metadata = FontMetadata::default();
        metadata.names.push(FontNameRecord {
            id: 16,
            language: "en".into(),
            text: "My Font".into(),
        });
        let mut host = Host::default();
        host.metadata.insert("Custom".into(), metadata);

        let mut state = FontOptionPreviewState::new("Custom", None, Locale::En);
        assert_eq!(state.name(&host), "My Font");
        assert_eq!(state.sample(&host), DEFAULT_SAMPLE_TEXT);
        assert_eq!(state.sample_style(), "\"Custom\", \"Adobe Blank 2\"");
        state.on_mounted(&mut host);
        assert_eq!(host.loaded, vec!["Custom".to_string()]);
        assert!(state.observer_active);
        state.on_intersection(&mut host, true);
        assert_eq!(host.previews, vec!["Custom".to_string()]);
        state.on_intersection(&mut host, false);
        assert_eq!(host.releases, vec!["Custom".to_string()]);
        assert!(state.released);
        state.on_unmounted(&mut host);
        assert_eq!(host.releases.len(), 2);
        assert!(!state.observer_active);

        let bundled = FontOptionPreviewState::new("Noto Sans SC Variable", None, Locale::Zh);
        assert_eq!(bundled.name(&host), "Noto Sans SC");
        assert_eq!(bundled.sample_style(), "\"Noto Sans SC Variable\", \"Adobe Blank 2\"");
        let mut label = FontOptionPreviewState::new("X", Some("Custom Label"), Locale::En);
        assert_eq!(label.name(&host), "Custom Label");
        label.host_visible = false;
        label.on_mounted(&mut host);
        assert!(!label.observer_active);
        label.intersection_supported = false;
        label.host_visible = true;
        label.on_mounted(&mut host);
        assert_eq!(host.previews.last().unwrap(), "X");
    }
}
