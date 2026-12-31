//! Port of `packages/app-components/src/extensions/plugins/PluginSectionList.vue` (69 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_client::src::composables::usePlugins::PluginViewModel;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/extensions/plugins/PluginSectionList.vue";
pub const TS_LINES: usize = 69;

pub const TS_FUNCTIONS: &[&str] = &["showsSection"];

pub const TS_EXPORTS: &[(&str, &str)] = &[("PluginListSection", "interface")];

#[derive(Clone, Debug, PartialEq)]
pub struct PluginListSection {
    pub key: String,
    pub title: String,
    pub rows: Vec<PluginViewModel>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PluginSectionListEvent {
    Details(PluginViewModel),
    Installed(PluginViewModel),
}

pub fn shows_section(row_count: usize) -> bool {
    row_count > 0
}

pub fn plugin_section_list_el(sections: &[PluginListSection], th: Theme) -> Div {
    let mut root = div().flex().flex_col().gap(px(12.));
    for section in sections {
        if !shows_section(section.rows.len()) {
            continue;
        }
        let mut group = div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(11.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(th.faint)
                    .child(section.title.clone()),
            );
        for row in &section.rows {
            group = group.child(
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
        root = root.child(group);
    }
    root
}

#[derive(Clone, Debug, PartialEq)]
pub struct PluginSectionListState {
    pub sections: Vec<PluginListSection>,
    pub installed: bool,
    pub events: Vec<PluginSectionListEvent>,
}

impl Default for PluginSectionListState {
    fn default() -> Self {
        Self {
            sections: Vec::new(),
            installed: false,
            events: Vec::new(),
        }
    }
}

impl PluginSectionListState {
    pub fn new(sections: Vec<PluginListSection>, installed: bool) -> Self {
        Self { sections, installed, events: Vec::new() }
    }

    pub fn sync_props(&mut self, sections: Vec<PluginListSection>, installed: bool) {
        self.sections = sections;
        self.installed = installed;
    }

    pub fn visible_sections(&self) -> Vec<PluginListSection> {
        self.sections
            .iter()
            .filter(|section| shows_section(section.rows.len()))
            .cloned()
            .collect()
    }

    pub fn emit_details(&mut self, row: PluginViewModel) {
        self.events.push(PluginSectionListEvent::Details(row));
    }

    pub fn emit_installed(&mut self, row: PluginViewModel) {
        self.events.push(PluginSectionListEvent::Installed(row));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn hides_empty_plugin_sections() {
        assert!(!shows_section(0));
        assert!(shows_section(3));
        let row = PluginViewModel { id: "p1".into(), ..Default::default() };
        let mut state = PluginSectionListState::new(
            vec![
                PluginListSection { key: "a".into(), title: "A".into(), rows: Vec::new() },
                PluginListSection { key: "b".into(), title: "B".into(), rows: vec![row.clone()] },
            ],
            true,
        );
        assert_eq!(state.visible_sections().len(), 1);
        assert_eq!(state.visible_sections()[0].key, "b");
        state.emit_details(row.clone());
        state.emit_installed(row);
        assert!(matches!(state.events[0], PluginSectionListEvent::Details(_)));
        assert!(matches!(state.events[1], PluginSectionListEvent::Installed(_)));
        state.sync_props(Vec::new(), false);
        assert!(state.visible_sections().is_empty());
        assert!(!state.installed);
    }
}
