//! Port of `packages/app-components/src/extensions/plugins/PluginRow.vue` (150 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_client::src::composables::usePlugins::PluginViewModel;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/extensions/plugins/PluginRow.vue";
pub const TS_LINES: usize = 150;

pub const TS_FUNCTIONS: &[&str] = &["resolvedVersion", "showsDescription"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn resolved_version<'a>(
    installed: Option<&'a str>,
    catalog: Option<&'a str>,
    capability: Option<&'a str>,
) -> Option<&'a str> {
    installed.or(catalog).or(capability).filter(|s| !s.is_empty())
}

pub fn shows_description(desc: Option<&str>) -> bool {
    desc.is_some_and(|d| !d.is_empty() && d != "-")
}

pub fn plugin_row_el(
    title: &str,
    version: Option<&str>,
    description: Option<&str>,
    th: Theme,
    trailing: Option<AnyElement>,
) -> Div {
    let mut info = div().flex().flex_col().gap(px(2.)).flex_1().min_w_0();
    let mut head = div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM).text_color(th.text).child(title.to_string()));
    if let Some(v) = version.filter(|s| !s.is_empty()) {
        head = head.child(div().text_size(px(11.)).text_color(th.faint).child(v.to_string()));
    }
    info = info.child(head);
    if shows_description(description) {
        info = info.child(
            div()
                .text_size(px(11.))
                .text_color(th.muted)
                .truncate()
                .child(description.unwrap_or("").to_string()),
        );
    }
    let mut row = div()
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
        .gap(px(10.))
        .child(info);
    if let Some(t) = trailing {
        row = row.child(t);
    }
    row
}

#[derive(Clone, Debug, PartialEq)]
pub enum PluginRowEvent {
    Details,
    Installed(PluginViewModel),
}

#[derive(Clone, Debug, PartialEq)]
pub struct PluginRowState {
    pub row: PluginViewModel,
    pub events: Vec<PluginRowEvent>,
}

impl PluginRowState {
    pub fn new(row: PluginViewModel) -> Self {
        Self { row, events: Vec::new() }
    }

    pub fn sync_row(&mut self, row: PluginViewModel) {
        self.row = row;
    }

    pub fn version(&self) -> Option<String> {
        resolved_version(
            self.row
                .installedPlugin
                .as_ref()
                .and_then(|plugin| plugin.version.as_deref()),
            self.row
                .catalogEntry
                .as_ref()
                .and_then(|entry| entry.version.as_deref()),
            self.row
                .capability
                .as_ref()
                .and_then(|capability| capability.version.as_deref()),
        )
        .map(str::to_string)
    }

    pub fn description(&self) -> Option<String> {
        let description = self
            .row
            .catalogEntry
            .as_ref()
            .and_then(|entry| entry.shortDescription.clone())
            .or(if self.row.shortDescription.is_empty() {
                None
            } else {
                Some(self.row.shortDescription.clone())
            });
        description.filter(|desc| shows_description(Some(desc)))
    }

    pub fn emit_details(&mut self) {
        self.events.push(PluginRowEvent::Details);
    }

    pub fn emit_installed(&mut self) {
        self.events.push(PluginRowEvent::Installed(self.row.clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_client::src::composables::usePlugins::{
        CapabilityStatus, MarketplaceEntry, PluginSummary,
    };

    #[core::prelude::v1::test]
    fn prioritizes_installed_version_and_hides_dash_description() {
        assert_eq!(resolved_version(Some("1.0"), Some("2.0"), Some("3.0")), Some("1.0"));
        assert_eq!(resolved_version(None, Some("2.0"), Some("3.0")), Some("2.0"));
        assert_eq!(resolved_version(None, None, Some("3.0")), Some("3.0"));
        assert_eq!(resolved_version(Some(""), None, None), None);
        assert!(!shows_description(Some("-")));
        assert!(shows_description(Some("Helps with PRs")));
    }

    #[core::prelude::v1::test]
    fn derives_version_description_and_forwards_events() {
        let row = PluginViewModel {
            id: "p1".into(),
            displayName: "Plugin".into(),
            shortDescription: "-".into(),
            installedPlugin: Some(PluginSummary {
                id: "p1".into(),
                version: Some("1.2.3".into()),
                ..Default::default()
            }),
            catalogEntry: Some(MarketplaceEntry {
                id: "p1".into(),
                version: Some("2.0.0".into()),
                shortDescription: Some("Useful plugin".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let mut state = PluginRowState::new(row);
        assert_eq!(state.version().as_deref(), Some("1.2.3"));
        assert_eq!(state.description().as_deref(), Some("Useful plugin"));
        state.emit_details();
        state.emit_installed();
        assert_eq!(state.events[0], PluginRowEvent::Details);
        assert!(matches!(state.events[1], PluginRowEvent::Installed(_)));

        let mut other = state.row.clone();
        other.installedPlugin = None;
        other.catalogEntry = None;
        other.capability = Some(CapabilityStatus {
            version: Some("3.0".into()),
            ..Default::default()
        });
        let mut state = PluginRowState::new(other);
        assert_eq!(state.version().as_deref(), Some("3.0"));
        assert_eq!(state.description(), None);
        state.row.shortDescription = "Short".into();
        assert_eq!(state.description().as_deref(), Some("Short"));
    }
}
