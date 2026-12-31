//! Port of `packages/app-components/src/settings/FontSettingsPage.vue` (760 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_client::src::lib::wrap_reorder::moved_order;
use crate::packages::app_core::src::composables::default_font_families::{
    font_family_kind, FontFamilyKind,
};
use crate::packages::app_core::src::composables::use_font_prefs::{
    effective_font_prefs, font_follows, font_modes, kimi_code_font_families, system_font_keyword,
    FontMode, FontPrefs, FontPrefsMap, FontTarget, FONT_SIZE_MAX, FONT_SIZE_MIN,
};
use crate::packages::app_core::src::composables::useLocalFonts::{
    local_font_search_names, LocalFontsState,
};
use crate::packages::app_core::src::lib::bundled_fonts::{
    bundled_fonts_of_kind, get_bundled_font, BundledFontKind,
};
use crate::packages::app_core::src::lib::font_metadata::{fontMetadataText, FontMetadata};
use crate::packages::app_components::src::settings::font_settings_labels::{
    font_chip_origin, font_family_label, FontChipOrigin,
};
use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/settings/FontSettingsPage.vue";
pub const TS_LINES: usize = 760;

pub fn font_settings_page_el(rows: Vec<AnyElement>, th: Theme) -> Div {
    let _ = th;
    let mut page = div().flex().flex_col().gap(px(10.));
    for row in rows {
        page = page.child(row);
    }
    page
}

pub const TS_FUNCTIONS: &[&str] = &[
    "modeDescription",
    "positionMenu",
    "onScrollOrResize",
    "isSelectedFamily",
    "matchesQuery",
    "onMenuScroll",
    "setFamilies",
    "prefillFamilies",
    "setMode",
    "addFamily",
    "removeFamily",
    "onRemoveChip",
    "moveFamily",
    "onDraft",
    "onDraftFocus",
    "onDraftBlur",
    "scrollActiveIntoView",
    "onDraftKeydown",
    "onChipPointerDown",
    "onChipKeydown",
    "onSize",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const MONO_TARGETS: &[&str] = &["code", "terminal"];
pub const MENU_GAP: f64 = 4.0;
pub const MENU_MARGIN: f64 = 8.0;
pub const MENU_MAX_HEIGHT: f64 = 240.0;
pub const FONT_MENU_PAGE_SIZE: usize = 60;

pub fn is_mono_target(target: &str) -> bool {
    MONO_TARGETS.contains(&target)
}

pub fn mode_label_key(mode: &str) -> Option<&'static str> {
    match mode {
        "system" => Some("settings.fontSystemDefault"),
        "kimi" => Some("settings.fontKimiDefault"),
        "custom" => Some("settings.fontModeCustom"),
        _ => None,
    }
}

pub trait FontSettingsHost {
    fn font_prefs(&self) -> FontPrefsMap;
    fn set_font_pref(&mut self, target: FontTarget, patch: Value);
    fn local_font_families(&self) -> Vec<String>;
    fn local_fonts_state(&self) -> LocalFontsState;
    fn ensure_local_fonts(&mut self);
    fn ensure_local_fonts_if_permitted(&mut self);
    fn font_metadata(&self, family: &str) -> Option<FontMetadata>;
    fn ensure_font_metadata(&mut self, family: &str);
    fn is_desktop(&self) -> bool;
    fn is_windows_desktop(&self) -> bool;
}

pub struct DesktopFontSettingsHost<'a> {
    pub prefs: &'a mut crate::packages::app_core::src::composables::use_font_prefs::FontPrefsController,
    pub text_system: Arc<TextSystem>,
    pub metadata: &'a mut crate::packages::app_client::src::composables::useFontMetadata::FontMetadataQueue,
    pub metadata_host: &'a mut dyn crate::packages::app_client::src::composables::useFontMetadata::FontMetadataHost,
    pub families: Vec<String>,
    pub local_state: LocalFontsState,
}

impl FontSettingsHost for DesktopFontSettingsHost<'_> {
    fn font_prefs(&self) -> FontPrefsMap { self.prefs.font_prefs().clone() }
    fn set_font_pref(&mut self, target: FontTarget, patch: Value) {
        self.prefs.set_font_pref(target, &patch);
        crate::packages::app_core::src::composables::use_font_prefs::refresh_font_cache_from(&json!({ "fonts": self.prefs.font_prefs().to_value() }));
    }
    fn local_font_families(&self) -> Vec<String> { self.families.clone() }
    fn local_fonts_state(&self) -> LocalFontsState { self.local_state }
    fn ensure_local_fonts(&mut self) {
        self.local_state = LocalFontsState::Querying;
        crate::packages::app_core::src::composables::useLocalFonts::ensure_local_fonts();
        self.families = crate::packages::app_core::src::composables::useLocalFonts::local_font_families();
        self.families.extend(self.text_system.all_font_names());
        self.families.sort_by_key(|family| family.to_lowercase()); self.families.dedup();
        self.local_state = crate::packages::app_core::src::composables::useLocalFonts::local_fonts_state();
    }
    fn ensure_local_fonts_if_permitted(&mut self) { if self.local_state == LocalFontsState::Idle { self.ensure_local_fonts(); } }
    fn font_metadata(&self, family: &str) -> Option<FontMetadata> { self.metadata.entry(family).and_then(|entry| entry.metadata.clone()) }
    fn ensure_font_metadata(&mut self, family: &str) { self.metadata.ensure_font_metadata(self.metadata_host, family, false); }
    fn is_desktop(&self) -> bool { true }
    fn is_windows_desktop(&self) -> bool { cfg!(target_os = "windows") }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontModeOption {
    pub value: FontMode,
    pub label: String,
    pub description: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MenuStyle {
    pub top: f64,
    pub left: f64,
    pub width: f64,
    pub max_height: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FieldRect {
    pub top: f64,
    pub bottom: f64,
    pub left: f64,
    pub width: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FontSettingsState {
    pub target: FontTarget,
    pub source_panel: String,
    pub locale: Locale,
    pub prefs: FontPrefsMap,
    pub local_families: Vec<String>,
    pub local_state: LocalFontsState,
    pub draft_text: String,
    pub combo_open: bool,
    pub active_index: isize,
    pub listbox_id: String,
    pub menu_style: MenuStyle,
    pub position_menu_pending: bool,
    pub visible_family_count: usize,
    pub scroll_menu_top_pending: bool,
    pub pending_focus_token_input: bool,
    pub pending_scroll_active_into_view: bool,
    pub previous_family_matches: Vec<String>,
    pub tracked: Vec<(String, Value)>,
    pub disposed: bool,
}

impl FontSettingsState {
    pub fn new(target: FontTarget, source_panel: &str, locale: Locale) -> Self {
        Self {
            target,
            source_panel: source_panel.to_string(),
            locale,
            prefs: FontPrefsMap::default(),
            local_families: Vec::new(),
            local_state: LocalFontsState::Idle,
            draft_text: String::new(),
            combo_open: false,
            active_index: -1,
            listbox_id: format!("fs-fonts-{}", target.as_str()),
            menu_style: MenuStyle::default(),
            position_menu_pending: false,
            visible_family_count: FONT_MENU_PAGE_SIZE,
            scroll_menu_top_pending: false,
            pending_focus_token_input: false,
            pending_scroll_active_into_view: false,
            previous_family_matches: Vec::new(),
            tracked: Vec::new(),
            disposed: false,
        }
    }

    pub fn sync(&mut self, host: &dyn FontSettingsHost) {
        self.prefs = host.font_prefs();
        self.local_families = host.local_font_families();
        self.local_state = host.local_fonts_state();
    }

    pub fn prefs(&self) -> &FontPrefs {
        self.prefs.get(self.target)
    }

    pub fn families(&self) -> &[String] {
        &self.prefs().families
    }

    pub fn mode(&self) -> FontMode {
        self.prefs().mode
    }

    pub fn follow_source(&self) -> Option<FontTarget> {
        font_follows(self.target)
    }

    pub fn follow_label(&self, locale: Locale) -> String {
        let key = if self.follow_source() == Some(FontTarget::Code) {
            "settings.fontFollowCode"
        } else {
            "settings.fontFollowUi"
        };
        t(locale, key).to_string()
    }

    pub fn is_mono(&self) -> bool {
        is_mono_target(self.target.as_str())
    }

    pub fn mode_description(&self, host: &dyn FontSettingsHost, mode: FontMode) -> String {
        let follow = self.follow_source();
        let key = match mode {
            FontMode::Same => {
                if follow == Some(FontTarget::Code) {
                    "settings.fontModeSameCodeDesc"
                } else {
                    "settings.fontModeSameUiDesc"
                }
            }
            FontMode::System => {
                if self.is_mono() {
                    "settings.fontModeSystemCodeDesc"
                } else {
                    "settings.fontModeSystemDesc"
                }
            }
            FontMode::Kimi => {
                if self.is_mono() {
                    "settings.fontModeKimiCodeDesc"
                } else {
                    "settings.fontModeKimiDesc"
                }
            }
            FontMode::Custom => "settings.fontModeCustomDesc",
        };
        let description = t(self.locale, key).to_string();
        if mode != FontMode::System || !host.is_windows_desktop() {
            return description;
        }
        let suffix = t(self.locale, "settings.fontModeSystemWindowsDesc");
        if self.locale == Locale::Zh {
            format!("{description}{suffix}")
        } else {
            format!("{description} {suffix}")
        }
    }

    pub fn mode_options(&self, host: &dyn FontSettingsHost) -> Vec<FontModeOption> {
        font_modes(self.target)
            .into_iter()
            .map(|mode| FontModeOption {
                value: mode,
                label: if mode == FontMode::Same {
                    self.follow_label(self.locale)
                } else {
                    t(
                        self.locale,
                        mode_label_key(mode.as_str()).unwrap_or("settings.fontModeCustom"),
                    )
                    .to_string()
                },
                description: self.mode_description(host, mode),
            })
            .collect()
    }

    pub fn position_menu(
        &mut self,
        field: FieldRect,
        window_height: f64,
        menu_height: f64,
    ) {
        let space_below = window_height - MENU_MARGIN - (field.bottom + MENU_GAP);
        let space_above = field.top - MENU_GAP - MENU_MARGIN;
        let up = menu_height > space_below && space_above > space_below;
        let max_h = 96.0_f64.max(MENU_MAX_HEIGHT.min(if up { space_above } else { space_below }));
        let final_h = menu_height.min(max_h);
        self.menu_style = MenuStyle {
            top: if up {
                (field.top - MENU_GAP - final_h).round()
            } else {
                (field.bottom + MENU_GAP).round()
            },
            left: field.left.round(),
            width: field.width.round(),
            max_height: max_h.round(),
        };
        self.position_menu_pending = false;
    }

    pub fn on_scroll_or_resize(&mut self, target_inside_menu: bool) {
        if target_inside_menu {
            return;
        }
        self.combo_open = false;
        self.active_index = -1;
    }

    pub fn on_mounted(&mut self, host: &mut dyn FontSettingsHost) {
        self.sync(host);
        host.ensure_local_fonts_if_permitted();
        self.on_local_fonts_changed(host);
    }

    pub fn on_unmounted(&mut self) {
        self.disposed = true;
    }

    pub fn fonts_loading(&self, host: &dyn FontSettingsHost) -> bool {
        host.local_fonts_state() == LocalFontsState::Querying
    }

    pub fn display_family(&self, host: &dyn FontSettingsHost, family: &str) -> String {
        let metadata_text = host
            .font_metadata(family)
            .map(|metadata| fontMetadataText(Some(&metadata), self.locale.as_str(), "name"))
            .filter(|text| !text.is_empty());
        font_family_label(family, metadata_text.as_deref(), |key| t(self.locale, key).to_string())
    }

    pub fn is_selected_family(&self, family: &str) -> bool {
        let bundled = get_bundled_font(family);
        self.families().iter().any(|selected| match bundled {
            Some(bundled) => get_bundled_font(selected).map(|font| font.family) == Some(bundled.family),
            None => selected.eq_ignore_ascii_case(family),
        })
    }

    pub fn matches_query(&self, host: &dyn FontSettingsHost, family: &str) -> bool {
        let needle = self.draft_text.trim().to_lowercase();
        if needle.is_empty() {
            return true;
        }
        if family.to_lowercase().contains(&needle)
            || self.display_family(host, family).to_lowercase().contains(&needle)
            || local_font_search_names(family)
                .iter()
                .any(|name| name.contains(&needle))
        {
            return true;
        }
        host.font_metadata(family).is_some_and(|metadata| {
            metadata.names.iter().any(|record| {
                matches!(record.id, 1 | 4 | 16) && record.text.to_lowercase().contains(&needle)
            })
        })
    }

    pub fn bundled_matches(&self, host: &dyn FontSettingsHost) -> Vec<String> {
        let kind = if self.is_mono() {
            BundledFontKind::Mono
        } else {
            BundledFontKind::Sans
        };
        bundled_fonts_of_kind(kind)
            .into_iter()
            .filter(|family| self.matches_query(host, family))
            .map(str::to_string)
            .collect()
    }

    pub fn system_keyword(&self) -> &'static str {
        system_font_keyword(self.target)
    }

    pub fn system_matches(&self, host: &dyn FontSettingsHost) -> Vec<String> {
        let keyword = self.system_keyword();
        let mut out = Vec::new();
        if self.matches_query(host, keyword) {
            out.push(keyword.to_string());
        }
        let families = self.local_families.clone();
        for family in families {
            if get_bundled_font(&family).is_none()
                && font_family_kind(&family) == FontFamilyKind::Font
                && !self.is_selected_family(&family)
                && self.matches_query(host, &family)
            {
                out.push(family);
            }
        }
        out
    }

    pub fn family_matches(&self, host: &dyn FontSettingsHost) -> Vec<String> {
        let mut out = self.bundled_matches(host);
        out.extend(self.system_matches(host));
        out
    }

    pub fn visible_family_matches(&self, host: &dyn FontSettingsHost) -> Vec<String> {
        self.family_matches(host)
            .into_iter()
            .take(self.visible_family_count)
            .collect()
    }

    pub fn add_candidate(&self, host: &dyn FontSettingsHost) -> Option<String> {
        let typed = self.draft_text.trim();
        if typed.is_empty()
            || font_family_kind(typed) == FontFamilyKind::Generic
            || self.is_selected_family(typed)
        {
            return None;
        }
        let needle = typed.to_lowercase();
        let listed = self.family_matches(host).into_iter().any(|family| {
            family.to_lowercase() == needle
                || self.display_family(host, &family).to_lowercase() == needle
        });
        if listed {
            None
        } else {
            Some(typed.to_string())
        }
    }

    pub fn add_index(&self, host: &dyn FontSettingsHost) -> isize {
        if self.add_candidate(host).is_none() {
            -1
        } else {
            self.family_matches(host).len() as isize
        }
    }

    pub fn show_unavailable_note(&self, host: &dyn FontSettingsHost) -> bool {
        !host.is_desktop() && host.local_fonts_state() == LocalFontsState::Unavailable
    }

    pub fn enabled_indexes(&self, host: &dyn FontSettingsHost) -> Vec<usize> {
        let mut out: Vec<usize> = self
            .family_matches(host)
            .into_iter()
            .enumerate()
            .filter(|(_, family)| !self.is_selected_family(family))
            .map(|(index, _)| index)
            .collect();
        let add = self.add_index(host);
        if add >= 0 {
            out.push(add as usize);
        }
        out
    }

    pub fn menu_visible(&self, host: &dyn FontSettingsHost) -> bool {
        self.combo_open
            && (self.fonts_loading(host)
                || !self.family_matches(host).is_empty()
                || self.add_candidate(host).is_some()
                || self.show_unavailable_note(host))
    }

    pub fn on_local_fonts_changed(&mut self, host: &mut dyn FontSettingsHost) {
        self.sync(host);
        let state = host.local_fonts_state();
        let families = host.local_font_families();
        if state == LocalFontsState::Idle && !families.is_empty() {
            host.ensure_local_fonts();
            self.sync(host);
        }
        if host.local_fonts_state() == LocalFontsState::Ready {
            for family in &families {
                host.ensure_font_metadata(family);
            }
        }
    }

    fn reset_list_state(&mut self) {
        self.visible_family_count = FONT_MENU_PAGE_SIZE;
        self.active_index = -1;
        self.scroll_menu_top_pending = true;
    }

    pub fn refresh_matches(&mut self, host: &dyn FontSettingsHost) {
        let next = self.family_matches(host);
        if self.active_index >= 0 && (self.active_index as usize) >= self.previous_family_matches.len()
        {
            self.active_index = self.add_index(host);
        } else if self.active_index >= 0 {
            if let Some(active) = self.previous_family_matches.get(self.active_index as usize) {
                if let Some(index) = next.iter().position(|family| family == active) {
                    self.active_index = index as isize;
                    self.visible_family_count =
                        self.visible_family_count.max(index + 1);
                } else {
                    self.active_index = -1;
                }
            }
        }
        self.previous_family_matches = next;
        if self.combo_open {
            self.position_menu_pending = true;
        }
    }

    pub fn on_menu_scroll(
        &mut self,
        host: &dyn FontSettingsHost,
        scroll_top: f64,
        client_height: f64,
        scroll_height: f64,
    ) -> bool {
        if scroll_top + client_height < scroll_height - client_height {
            return false;
        }
        let total = self.family_matches(host).len();
        self.visible_family_count = FONT_MENU_PAGE_SIZE.max(
            total.min(self.visible_family_count + FONT_MENU_PAGE_SIZE),
        );
        true
    }

    pub fn chip_origins(&self) -> Vec<Option<FontChipOrigin>> {
        self.families()
            .iter()
            .map(|family| {
                font_chip_origin(family, &self.local_families, self.local_state.as_str())
            })
            .collect()
    }

    pub fn set_families(&mut self, host: &mut dyn FontSettingsHost, next: &[String]) {
        host.set_font_pref(self.target, json!({ "families": next }));
        self.sync(host);
        self.reset_list_state();
        self.refresh_matches(host);
    }

    pub fn prefill_families(
        &self,
        host: &dyn FontSettingsHost,
        from: FontMode,
    ) -> Vec<String> {
        if from == FontMode::Kimi {
            return kimi_code_font_families(self.target);
        }
        if from == FontMode::Same {
            let keyword = system_font_keyword(self.target);
            return effective_font_prefs(&self.prefs, self.target)
                .families
                .into_iter()
                .filter(|family| family != keyword)
                .collect();
        }
        let _ = host;
        Vec::new()
    }

    pub fn set_mode(&mut self, host: &mut dyn FontSettingsHost, value: &str) -> bool {
        let Some(next) = font_modes(self.target)
            .into_iter()
            .find(|candidate| candidate.as_str() == value)
        else {
            return false;
        };
        if next == self.mode() {
            return false;
        }
        let patch = if next == FontMode::Custom && self.families().is_empty() {
            let prefill = self.prefill_families(host, self.mode());
            json!({ "mode": next.as_str(), "families": prefill })
        } else {
            json!({ "mode": next.as_str() })
        };
        host.set_font_pref(self.target, patch);
        self.sync(host);
        self.tracked.push((
            "settings_changed".to_string(),
            json!({
                "key": format!("font-{}", self.target.as_str()),
                "value": next.as_str(),
                "source_panel": self.source_panel,
            }),
        ));
        self.draft_text.clear();
        self.combo_open = false;
        self.active_index = -1;
        self.refresh_matches(host);
        true
    }

    pub fn add_family(&mut self, host: &mut dyn FontSettingsHost, name: &str) -> bool {
        let typed = name.trim();
        let resolved = get_bundled_font(typed)
            .map(|font| font.family.to_string())
            .or_else(|| {
                self.local_families
                    .iter()
                    .find(|candidate| candidate.eq_ignore_ascii_case(typed))
                    .cloned()
            })
            .or_else(|| {
                let needle = typed.to_lowercase();
                self.local_families.iter().find_map(|candidate| {
                    host.font_metadata(candidate).and_then(|metadata| {
                        metadata.names.iter().any(|record| {
                            matches!(record.id, 1 | 16) && record.text.to_lowercase() == needle
                        }).then(|| candidate.clone())
                    })
                })
            })
            .unwrap_or_else(|| typed.to_string());
        self.draft_text.clear();
        self.active_index = -1;
        if resolved.is_empty()
            || font_family_kind(&resolved) == FontFamilyKind::Generic
            || self.is_selected_family(&resolved)
        {
            self.refresh_matches(host);
            return false;
        }
        let mut next = self.families().to_vec();
        next.push(resolved);
        self.set_families(host, &next);
        true
    }

    pub fn remove_family(&mut self, host: &mut dyn FontSettingsHost, index: usize) -> bool {
        let families = self.families();
        if index >= families.len() {
            return false;
        }
        let next: Vec<String> = families
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != index)
            .map(|(_, family)| family.clone())
            .collect();
        self.set_families(host, &next);
        true
    }

    pub fn on_remove_chip(&mut self, host: &mut dyn FontSettingsHost, index: usize) -> bool {
        let removed = self.remove_family(host, index);
        if removed {
            self.pending_focus_token_input = true;
        }
        removed
    }

    pub fn move_family(&mut self, host: &mut dyn FontSettingsHost, index: usize, delta: i32) -> bool {
        let families = self.families();
        let Some(to_index) = index.checked_add_signed(delta as isize) else {
            return false;
        };
        if index >= families.len() || to_index >= families.len() {
            return false;
        }
        let mut next = families.to_vec();
        next.swap(index, to_index);
        self.set_families(host, &next);
        true
    }

    pub fn move_family_to(
        &mut self,
        host: &mut dyn FontSettingsHost,
        family: &str,
        to: usize,
    ) -> bool {
        let Some(from) = self.families().iter().position(|item| item == family) else {
            return false;
        };
        if to >= self.families().len() {
            return false;
        }
        let next = moved_order(self.families(), from, to);
        self.set_families(host, &next);
        true
    }

    pub fn on_draft(&mut self, host: &dyn FontSettingsHost, value: &str) {
        self.draft_text = value.to_string();
        self.active_index = -1;
        self.combo_open = true;
        self.visible_family_count = FONT_MENU_PAGE_SIZE;
        self.scroll_menu_top_pending = true;
        self.refresh_matches(host);
    }

    pub fn on_draft_focus(&mut self, host: &mut dyn FontSettingsHost) {
        host.ensure_local_fonts();
        self.sync(host);
        self.combo_open = true;
    }

    pub fn on_draft_blur(&mut self) {
        self.combo_open = false;
        self.active_index = -1;
    }

    pub fn on_draft_keydown(
        &mut self,
        host: &mut dyn FontSettingsHost,
        key: &str,
        is_ime: bool,
    ) -> bool {
        if is_ime {
            return false;
        }
        if key == "ArrowDown" || key == "ArrowUp" {
            if !self.combo_open {
                self.combo_open = true;
                return true;
            }
            let indexes = self.enabled_indexes(host);
            if indexes.is_empty() {
                return true;
            }
            let current = indexes
                .iter()
                .position(|index| *index as isize == self.active_index)
                .map(|index| index as isize)
                .unwrap_or(-1);
            let len = indexes.len() as isize;
            let next = if key == "ArrowDown" {
                (current + 1).rem_euclid(len)
            } else if current < 0 {
                len - 1
            } else {
                (current - 1).rem_euclid(len)
            };
            self.active_index = indexes.get(next as usize).map(|index| *index as isize).unwrap_or(-1);
            self.visible_family_count = self
                .visible_family_count
                .max((self.active_index.max(0) as usize) + 1);
            self.pending_scroll_active_into_view = true;
            self.refresh_matches(host);
            return true;
        }
        if key == "Enter" {
            let matches = self.family_matches(host);
            if self.active_index >= 0 {
                if let Some(family) = matches.get(self.active_index as usize) {
                    self.add_family(host, family);
                    return true;
                }
            }
            if !self.draft_text.trim().is_empty() {
                self.add_family(host, &self.draft_text.clone());
            }
            return true;
        }
        if key == "Escape" {
            if self.combo_open {
                self.combo_open = false;
                self.active_index = -1;
            }
            return true;
        }
        if key == "Backspace" && self.draft_text.is_empty() && !self.families().is_empty() {
            let last = self.families().len() - 1;
            self.remove_family(host, last);
            return true;
        }
        false
    }

    pub fn on_chip_keydown(
        &mut self,
        host: &mut dyn FontSettingsHost,
        index: usize,
        key: &str,
    ) -> bool {
        if key == "ArrowLeft" {
            return self.move_family(host, index, -1);
        }
        if key == "ArrowRight" {
            return self.move_family(host, index, 1);
        }
        if key == "Backspace" || key == "Delete" {
            let removed = self.remove_family(host, index);
            if removed {
                self.pending_focus_token_input = true;
            }
            return removed;
        }
        false
    }

    pub fn on_size(&mut self, host: &mut dyn FontSettingsHost, value: Option<i32>) -> bool {
        let previous = self.prefs().size;
        let raw = match value {
            Some(size) => {
                let clamped = size.clamp(FONT_SIZE_MIN, FONT_SIZE_MAX);
                json!(clamped)
            }
            None => Value::Null,
        };
        host.set_font_pref(self.target, json!({ "size": raw }));
        self.sync(host);
        let size = self.prefs().size;
        if size == previous {
            return false;
        }
        self.tracked.push((
            "settings_changed".to_string(),
            json!({
                "key": format!("font-{}-size", self.target.as_str()),
                "value": size.map(|value| value.to_string()).unwrap_or_else(|| "default".to_string()),
                "source_panel": self.source_panel,
            }),
        ));
        true
    }

    pub fn on_chip_pointer_down(&mut self, index: usize) -> Option<usize> {
        Some(index)
    }
}

fn scroll_active_into_view(listbox_id: &str, active_index: isize) -> Option<String> {
    if active_index < 0 {
        return None;
    }
    Some(format!("{listbox_id}-opt-{active_index}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct Host {
        prefs: FontPrefsMap,
        families: Vec<String>,
        state: LocalFontsState,
        metadata: HashMap<String, FontMetadata>,
        desktop: bool,
        windows: bool,
        ensured: Vec<String>,
    }

    impl Default for Host {
        fn default() -> Self {
            Self {
                prefs: FontPrefsMap::default(),
                families: Vec::new(),
                state: LocalFontsState::Ready,
                metadata: HashMap::new(),
                desktop: true,
                windows: false,
                ensured: Vec::new(),
            }
        }
    }

    impl FontSettingsHost for Host {
        fn font_prefs(&self) -> FontPrefsMap {
            self.prefs.clone()
        }
        fn set_font_pref(&mut self, target: FontTarget, patch: Value) {
            let stored = json!({ target.as_str(): patch });
            let original = self.prefs.to_value();
            let mut raw = original;
            if let (Some(obj), Some(patch_obj)) = (raw.as_object_mut(), stored.as_object()) {
                for (key, value) in patch_obj {
                    let target_val = obj.entry(key.clone()).or_insert_with(|| json!({}));
                    if let (Some(existing), Some(patch)) = (target_val.as_object_mut(), value.as_object()) {
                        for (k, v) in patch {
                            existing.insert(k.clone(), v.clone());
                        }
                    }
                }
            }
            let mut map = self.prefs.clone();
            let next = crate::packages::app_core::src::composables::use_font_prefs::sanitize_font_prefs(
                &raw[target.as_str()],
                Some(target),
            );
            map.set(target, next);
            self.prefs = map;
        }
        fn local_font_families(&self) -> Vec<String> {
            self.families.clone()
        }
        fn local_fonts_state(&self) -> LocalFontsState {
            self.state
        }
        fn ensure_local_fonts(&mut self) {}
        fn ensure_local_fonts_if_permitted(&mut self) {}
        fn font_metadata(&self, family: &str) -> Option<FontMetadata> {
            self.metadata.get(family).cloned()
        }
        fn ensure_font_metadata(&mut self, family: &str) {
            self.ensured.push(family.to_string());
        }
        fn is_desktop(&self) -> bool {
            self.desktop
        }
        fn is_windows_desktop(&self) -> bool {
            self.windows
        }
    }

    #[core::prelude::v1::test]
    fn identifies_mono_targets_and_mode_label_keys() {
        assert!(is_mono_target("code"));
        assert!(is_mono_target("terminal"));
        assert!(!is_mono_target("ui"));
        assert_eq!(mode_label_key("kimi"), Some("settings.fontKimiDefault"));
        assert_eq!(mode_label_key("same"), None);
    }

    #[core::prelude::v1::test]
    fn builds_mode_options_and_windows_description() {
        let mut host = Host { windows: true, ..Host::default() };
        let state = FontSettingsState::new(FontTarget::Transcript, "settings", Locale::Zh);
        let options = state.mode_options(&host);
        assert_eq!(
            options.iter().map(|o| o.value).collect::<Vec<_>>(),
            vec![FontMode::Same, FontMode::Kimi, FontMode::System, FontMode::Custom]
        );
        assert_eq!(options[0].label, t(Locale::Zh, "settings.fontFollowUi"));
        let system = options.iter().find(|o| o.value == FontMode::System).unwrap();
        assert!(system
            .description
            .ends_with(t(Locale::Zh, "settings.fontModeSystemWindowsDesc")));
        host.windows = false;
        let state = FontSettingsState::new(FontTarget::Ui, "settings", Locale::En);
        assert!(!state.mode_options(&host)[2]
            .description
            .contains(t(Locale::En, "settings.fontModeSystemWindowsDesc")));
    }

    #[core::prelude::v1::test]
    fn positions_menu_above_or_below_and_closes_on_outside_scroll() {
        let mut state = FontSettingsState::new(FontTarget::Ui, "settings", Locale::En);
        state.position_menu(
            FieldRect { top: 500.0, bottom: 530.0, left: 10.0, width: 200.0 },
            600.0,
            200.0,
        );
        assert_eq!(state.menu_style.top, 500.0 - 4.0 - 200.0);
        assert_eq!(state.menu_style.max_height, 240.0);
        state.position_menu(
            FieldRect { top: 100.0, bottom: 130.0, left: 10.6, width: 200.4 },
            600.0,
            100.0,
        );
        assert_eq!(state.menu_style.top, 134.0);
        assert_eq!(state.menu_style.left, 11.0);
        state.combo_open = true;
        state.active_index = 2;
        state.on_scroll_or_resize(true);
        assert!(state.combo_open);
        state.on_scroll_or_resize(false);
        assert!(!state.combo_open);
        assert_eq!(state.active_index, -1);
    }

    #[core::prelude::v1::test]
    fn filters_fonts_and_handles_keyboard_add_and_remove() {
        let mut host = Host {
            families: vec!["Inter".into(), "Missing".into(), "Custom".into()],
            ..Host::default()
        };
        let mut metadata = FontMetadata::default();
        metadata.names.push(crate::packages::app_core::src::lib::font_metadata::FontNameRecord {
            id: 16,
            language: "en".into(),
            text: "Custom Display".into(),
        });
        host.metadata.insert("Custom".into(), metadata);
        let mut state = FontSettingsState::new(FontTarget::Ui, "settings", Locale::En);
        state.on_mounted(&mut host);
        assert_eq!(host.ensured, vec!["Inter", "Missing", "Custom"]);
        state.on_draft(&host, "custom");
        let matches = state.family_matches(&host);
        assert!(matches.contains(&"Custom".to_string()));
        assert_eq!(state.display_family(&host, "Custom"), "Custom Display");
        assert!(state.menu_visible(&host));

        assert!(state.on_draft_keydown(&mut host, "ArrowDown", false));
        assert!(state.active_index >= 0);
        let active = state.active_index as usize;
        let family = state.family_matches(&host)[active].clone();
        assert!(state.on_draft_keydown(&mut host, "Enter", false));
        assert!(state.families().contains(&family));
        assert_eq!(state.draft_text, "");

        state.on_draft(&host, "Brand New Font");
        assert_eq!(state.add_candidate(&host), Some("Brand New Font".into()));
        assert!(state.on_draft_keydown(&mut host, "Enter", false));
        assert!(state.families().contains(&"Brand New Font".to_string()));
        let count = state.families().len();
        assert!(state.on_draft_keydown(&mut host, "Backspace", false));
        assert_eq!(state.families().len(), count - 1);
        state.on_draft(&host, "x");
        assert!(state.on_draft_keydown(&mut host, "Escape", false));
        assert!(!state.combo_open);
        assert!(state.on_menu_scroll(&host, 0.0, 100.0, 1000.0) == false);
        state.draft_text.clear();
        state.local_families.extend((0..70).map(|i| format!("Extra Font {i}")));
        assert!(state.on_menu_scroll(&host, 850.0, 100.0, 1000.0));
        assert!(state.visible_family_count > FONT_MENU_PAGE_SIZE);
    }

    #[core::prelude::v1::test]
    fn changes_mode_tracks_events_and_reorders_families() {
        let mut host = Host::default();
        let mut state = FontSettingsState::new(FontTarget::Code, "mobile_settings", Locale::En);
        state.on_mounted(&mut host);
        assert_eq!(state.families(), &[] as &[String]);
        assert!(state.set_mode(&mut host, "custom"));
        assert_eq!(
            state.families(),
            &["JetBrains Mono Variable".to_string()]
        );
        assert_eq!(state.mode(), FontMode::Custom);
        assert_eq!(
            state.tracked.last().unwrap().1["value"],
            json!("custom")
        );

        assert!(state.add_family(&mut host, "Fira Code"));
        assert!(state.add_family(&mut host, "Cascadia Code"));
        let families = state.families().to_vec();
        assert_eq!(families, vec!["JetBrains Mono Variable", "Fira Code", "Cascadia Code"]);
        assert!(state.move_family(&mut host, 0, 1));
        assert_eq!(
            state.families(),
            &["Fira Code".to_string(), "JetBrains Mono Variable".to_string(), "Cascadia Code".to_string()]
        );
        assert!(state.move_family_to(&mut host, "Cascadia Code", 0));
        assert_eq!(state.families()[0], "Cascadia Code");
        assert!(state.on_chip_keydown(&mut host, 0, "Delete"));
        assert!(state.pending_focus_token_input);
        assert!(!state.families().contains(&"Cascadia Code".to_string()));

        let mut terminal = FontSettingsState::new(FontTarget::Terminal, "settings", Locale::En);
        terminal.on_mounted(&mut host);
        assert!(!terminal.on_size(&mut host, None));
        assert!(terminal.on_size(&mut host, Some(14)));
        assert_eq!(terminal.prefs().size, Some(14));
        assert_eq!(terminal.tracked.last().unwrap().1["value"], json!("14"));
        assert!(terminal.on_size(&mut host, None));
        assert_eq!(terminal.prefs().size, None);
        assert_eq!(terminal.tracked.last().unwrap().1["value"], json!("default"));

        assert!(state.set_mode(&mut host, "kimi"));
        assert_eq!(state.mode(), FontMode::Kimi);
        assert!(!state.set_mode(&mut host, "bogus"));
        let options = state.mode_options(&host);
        assert!(options.iter().all(|o| !o.description.is_empty()));
    }
}
