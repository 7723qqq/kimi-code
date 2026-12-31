//! Port of `packages/app-components/src/extensions/plugins/InstalledPlugins.vue` (37 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_client::src::composables::usePlugins::PluginViewModel;
use crate::packages::app_components::src::settings::plugin_section_list::PluginListSection;
use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/extensions/plugins/InstalledPlugins.vue";
pub const TS_LINES: usize = 37;

pub const TS_FUNCTIONS: &[&str] = &["isEmpty"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn is_empty(installed_count: usize) -> bool {
    installed_count == 0
}

pub fn installed_plugins_el(
    custom_rows: &[PluginViewModel],
    marketplace_rows: &[PluginViewModel],
    locale: Locale,
    th: Theme,
) -> Div {
    let total = custom_rows.len() + marketplace_rows.len();
    if is_empty(total) {
        return div()
            .p(px(16.))
            .text_size(px(12.))
            .text_color(th.faint)
            .child(t(locale, "settings.plugins.empty").to_string());
    }
    let mut root = div().flex().flex_col().gap(px(12.));
    for (title_key, rows) in [
        ("settings.plugins.custom", custom_rows),
        ("settings.plugins.marketplaceGroup", marketplace_rows),
    ] {
        if rows.is_empty() {
            continue;
        }
        let mut sec = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(11.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(th.faint)
                    .child(t(locale, title_key).to_string()),
            );
        for row in rows {
            sec = sec.child(
                div()
                    .rounded(px(8.))
                    .border(px(1.))
                    .border_color(th.line)
                    .bg(th.surface)
                    .px(px(10.))
                    .py(px(6.))
                    .text_size(px(12.))
                    .text_color(th.text)
                    .child(row.displayName.clone()),
            );
        }
        root = root.child(sec);
    }
    root
}

#[derive(Clone, Debug, PartialEq)]
pub enum InstalledPluginsEvent {
    Details(PluginViewModel),
}

#[derive(Clone, Debug, PartialEq)]
pub struct InstalledPluginsState {
    pub custom_rows: Vec<PluginViewModel>,
    pub marketplace_rows: Vec<PluginViewModel>,
    pub locale: Locale,
    pub events: Vec<InstalledPluginsEvent>,
}

impl Default for InstalledPluginsState {
    fn default() -> Self {
        Self {
            custom_rows: Vec::new(),
            marketplace_rows: Vec::new(),
            locale: Locale::En,
            events: Vec::new(),
        }
    }
}

impl InstalledPluginsState {
    pub fn new(
        custom_rows: Vec<PluginViewModel>,
        marketplace_rows: Vec<PluginViewModel>,
        locale: Locale,
    ) -> Self {
        Self {
            custom_rows,
            marketplace_rows,
            locale,
            events: Vec::new(),
        }
    }

    pub fn sync_rows(
        &mut self,
        custom_rows: Vec<PluginViewModel>,
        marketplace_rows: Vec<PluginViewModel>,
    ) {
        self.custom_rows = custom_rows;
        self.marketplace_rows = marketplace_rows;
    }

    pub fn all_rows_count(&self) -> usize {
        self.custom_rows.len() + self.marketplace_rows.len()
    }

    pub fn is_empty(&self) -> bool {
        is_empty(self.all_rows_count())
    }

    pub fn sections(&self, locale: Locale) -> Vec<PluginListSection> {
        vec![
            PluginListSection {
                key: "custom".to_string(),
                title: t(locale, "settings.plugins.custom").to_string(),
                rows: self.custom_rows.clone(),
            },
            PluginListSection {
                key: "marketplace".to_string(),
                title: t(locale, "settings.plugins.marketplaceGroup").to_string(),
                rows: self.marketplace_rows.clone(),
            },
        ]
    }

    pub fn emit_details(&mut self, row: PluginViewModel) {
        self.events.push(InstalledPluginsEvent::Details(row));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str) -> PluginViewModel {
        PluginViewModel { id: id.into(), displayName: id.into(), ..Default::default() }
    }

    #[core::prelude::v1::test]
    fn detects_empty_installed_plugins_list() {
        assert!(is_empty(0));
        assert!(!is_empty(2));
    }

    #[core::prelude::v1::test]
    fn builds_custom_and_marketplace_sections_and_forwards_details() {
        let mut state = InstalledPluginsState::new(vec![row("custom")], vec![row("market")], Locale::En);
        assert!(!state.is_empty());
        assert_eq!(state.all_rows_count(), 2);
        let sections = state.sections(Locale::En);
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[0].key, "custom");
        assert_eq!(sections[0].title, t(Locale::En, "settings.plugins.custom"));
        assert_eq!(sections[1].title, t(Locale::En, "settings.plugins.marketplaceGroup"));
        assert_eq!(sections[0].rows.len(), 1);
        state.emit_details(row("custom"));
        assert!(matches!(state.events.last(), Some(InstalledPluginsEvent::Details(r)) if r.id == "custom"));
        state.sync_rows(Vec::new(), Vec::new());
        assert!(state.is_empty());
    }
}
