//! Port of `packages/app-components/src/extensions/plugins/PluginMarketplace.vue` (53 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_client::src::composables::usePlugins::PluginViewModel;
use crate::packages::app_components::src::settings::plugin_section_list::PluginListSection;
use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/extensions/plugins/PluginMarketplace.vue";
pub const TS_LINES: usize = 53;

pub const TS_FUNCTIONS: &[&str] = &["matchesSearch", "emptyTitleKey"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn matches_search(display_name: &str, short_description: Option<&str>, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    display_name.to_lowercase().contains(&q)
        || short_description.is_some_and(|d| d.to_lowercase().contains(&q))
}

pub fn empty_title_key(search: &str) -> &'static str {
    if search.trim().is_empty() {
        "settings.plugins.empty"
    } else {
        "settings.plugins.searchEmpty"
    }
}

pub fn plugin_marketplace_el(
    rows: &[PluginViewModel],
    search: &str,
    locale: Locale,
    th: Theme,
) -> Div {
    let mut root = div().flex().flex_col().gap(px(6.));
    if rows.is_empty() {
        return root.child(
            div()
                .p(px(16.))
                .text_size(px(12.))
                .text_color(th.faint)
                .child(t(locale, empty_title_key(search)).to_string()),
        );
    }
    for row in rows {
        root = root.child(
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
    root
}

#[derive(Clone, Debug, PartialEq)]
pub enum PluginMarketplaceEvent {
    Details(PluginViewModel),
    Installed(PluginViewModel),
}

#[derive(Clone, Debug, PartialEq)]
pub struct PluginMarketplaceState {
    pub search: String,
    pub official_rows: Vec<PluginViewModel>,
    pub curated_rows: Vec<PluginViewModel>,
    pub locale: Locale,
    pub events: Vec<PluginMarketplaceEvent>,
}

impl Default for PluginMarketplaceState {
    fn default() -> Self {
        Self {
            search: String::new(),
            official_rows: Vec::new(),
            curated_rows: Vec::new(),
            locale: Locale::En,
            events: Vec::new(),
        }
    }
}

impl PluginMarketplaceState {
    pub fn new(
        official_rows: Vec<PluginViewModel>,
        curated_rows: Vec<PluginViewModel>,
        search: &str,
        locale: Locale,
    ) -> Self {
        Self {
            search: search.to_string(),
            official_rows,
            curated_rows,
            locale,
            events: Vec::new(),
        }
    }

    pub fn sync_props(
        &mut self,
        official_rows: Vec<PluginViewModel>,
        curated_rows: Vec<PluginViewModel>,
        search: &str,
    ) {
        self.official_rows = official_rows;
        self.curated_rows = curated_rows;
        self.search = search.to_string();
    }

    fn row_matches_search(row: &PluginViewModel, search: &str) -> bool {
        let description = row
            .catalogEntry
            .as_ref()
            .and_then(|entry| entry.shortDescription.as_deref())
            .or(if row.shortDescription.is_empty() {
                None
            } else {
                Some(row.shortDescription.as_str())
            });
        matches_search(&row.displayName, description, search)
    }

    pub fn visible_official_rows(&self) -> Vec<PluginViewModel> {
        let search = self.search.clone();
        self.official_rows
            .iter()
            .filter(|row| Self::row_matches_search(row, &search))
            .cloned()
            .collect()
    }

    pub fn visible_curated_rows(&self) -> Vec<PluginViewModel> {
        let search = self.search.clone();
        self.curated_rows
            .iter()
            .filter(|row| Self::row_matches_search(row, &search))
            .cloned()
            .collect()
    }

    pub fn sections(&self, locale: Locale) -> Vec<PluginListSection> {
        vec![
            PluginListSection {
                key: "official".to_string(),
                title: t(locale, "settings.plugins.official").to_string(),
                rows: self.visible_official_rows(),
            },
            PluginListSection {
                key: "curated".to_string(),
                title: t(locale, "settings.plugins.curated").to_string(),
                rows: self.visible_curated_rows(),
            },
        ]
    }

    pub fn empty_title(&self, locale: Locale) -> String {
        t(locale, empty_title_key(&self.search)).to_string()
    }

    pub fn emit_details(&mut self, row: PluginViewModel) {
        self.events.push(PluginMarketplaceEvent::Details(row));
    }

    pub fn emit_installed(&mut self, row: PluginViewModel) {
        self.events.push(PluginMarketplaceEvent::Installed(row));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_client::src::composables::usePlugins::MarketplaceEntry;

    fn row(id: &str, name: &str, short: &str) -> PluginViewModel {
        PluginViewModel {
            id: id.into(),
            displayName: name.into(),
            shortDescription: short.into(),
            catalogEntry: Some(MarketplaceEntry {
                id: id.into(),
                displayName: name.into(),
                shortDescription: Some(short.into()),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[core::prelude::v1::test]
    fn filters_marketplace_plugins_by_name_or_description() {
        assert!(matches_search("GitHub", Some("PR helper"), "pr"));
        assert!(!matches_search("GitHub", Some("PR helper"), "slack"));
        assert_eq!(empty_title_key("  "), "settings.plugins.empty");
        assert_eq!(empty_title_key("foo"), "settings.plugins.searchEmpty");
    }

    #[core::prelude::v1::test]
    fn filters_sections_and_forwards_events() {
        let mut state = PluginMarketplaceState::new(
            vec![row("gh", "GitHub", "PR helper")],
            vec![row("jira", "Jira", "Issue tracker")],
            "pr",
            Locale::En,
        );
        assert_eq!(state.visible_official_rows().len(), 1);
        assert!(state.visible_curated_rows().is_empty());
        let sections = state.sections(Locale::En);
        assert_eq!(sections[0].key, "official");
        assert_eq!(sections[1].key, "curated");
        assert_eq!(sections[0].title, t(Locale::En, "settings.plugins.official"));
        assert_eq!(state.empty_title(Locale::En), t(Locale::En, "settings.plugins.searchEmpty"));

        state.search = "jira".into();
        assert!(state.visible_official_rows().is_empty());
        assert_eq!(state.visible_curated_rows().len(), 1);
        let details = row("jira", "Jira", "Issue tracker");
        state.emit_details(details.clone());
        state.emit_installed(details);
        assert!(matches!(state.events[0], PluginMarketplaceEvent::Details(_)));
        assert!(matches!(state.events[1], PluginMarketplaceEvent::Installed(_)));
        state.sync_props(Vec::new(), Vec::new(), " ");
        assert_eq!(state.empty_title(Locale::En), t(Locale::En, "settings.plugins.empty"));
    }
}
