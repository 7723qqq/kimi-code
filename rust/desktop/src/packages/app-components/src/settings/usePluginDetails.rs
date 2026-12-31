//! Port of `packages/app-components/src/extensions/plugins/usePluginDetails.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_client::src::composables::usePlugins::PluginViewModel;

pub const TS_SOURCE: &str = "packages/app-components/src/extensions/plugins/usePluginDetails.ts";
pub const TS_LINES: usize = 61;

pub const TS_FUNCTIONS: &[&str] = &["usePluginDetails"];

pub const PLUGIN_DETAILS_SELECTION_KEY: &str = "pluginDetailsSelection";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PluginSourceView {
    Marketplace,
    Installed,
}

pub fn plugin_selection_id(row: &PluginViewModel, view: PluginSourceView) -> String {
    match view {
        PluginSourceView::Installed => row
            .installedPlugin
            .as_ref()
            .map(|plugin| plugin.id.clone())
            .unwrap_or_else(|| row.id.clone()),
        PluginSourceView::Marketplace => row.id.clone(),
    }
}

pub trait PluginDetailsView {
    fn focus_details_header(&mut self);
    fn focus_plugin_row(&mut self, row_id: &str);
    fn focus_selected_tab(&mut self);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopPluginDetailsView {
    pub focused_row: Option<String>,
    pub header_focused: bool,
    pub tab_focused: bool,
}

impl PluginDetailsView for DesktopPluginDetailsView {
    fn focus_details_header(&mut self) { self.header_focused = true; }
    fn focus_plugin_row(&mut self, row_id: &str) { self.focused_row = Some(row_id.to_string()); }
    fn focus_selected_tab(&mut self) { self.tab_focused = true; }
}

/// State machine behind `usePluginDetails`: selection by view-specific id,
/// close-on-missing-row watch, and focus restoration on open/close.
pub struct PluginDetailsController {
    active_view: PluginSourceView,
    selected_row_id: Option<String>,
    details_return_row_id: Option<String>,
}

impl PluginDetailsController {
    pub fn new(active_view: PluginSourceView) -> Self {
        Self { active_view, selected_row_id: None, details_return_row_id: None }
    }

    pub fn active_view(&self) -> PluginSourceView {
        self.active_view
    }

    pub fn set_active_view(&mut self, view: PluginSourceView) {
        self.active_view = view;
    }

    pub fn selected_row_id(&self) -> Option<&str> {
        self.selected_row_id.as_deref()
    }

    pub fn details_return_row_id(&self) -> Option<&str> {
        self.details_return_row_id.as_deref()
    }

    pub fn selected_row<'a>(
        &self,
        installed_rows: &'a [PluginViewModel],
        marketplace_rows: &'a [PluginViewModel],
    ) -> Option<&'a PluginViewModel> {
        let id = self.selected_row_id.as_deref()?;
        let rows = match self.active_view {
            PluginSourceView::Installed => installed_rows,
            PluginSourceView::Marketplace => marketplace_rows,
        };
        rows.iter().find(|row| plugin_selection_id(row, self.active_view) == id)
    }

    pub fn open_details(
        &mut self,
        row: &PluginViewModel,
        view: &mut dyn PluginDetailsView,
        on_before_open: Option<&mut dyn FnMut()>,
    ) {
        self.details_return_row_id = Some(row.id.clone());
        if let Some(callback) = on_before_open {
            callback();
        }
        self.selected_row_id = Some(plugin_selection_id(row, self.active_view));
        view.focus_details_header();
    }

    pub fn close_details(&mut self, view: &mut dyn PluginDetailsView) {
        self.selected_row_id = None;
        match self.details_return_row_id.take() {
            Some(row_id) => view.focus_plugin_row(&row_id),
            None => view.focus_selected_tab(),
        }
    }

    pub fn clear_details(&mut self) {
        self.selected_row_id = None;
    }

    /// `watch(selectedRow, ...)`: close when the selected row disappears.
    pub fn reconcile_selection(
        &mut self,
        installed_rows: &[PluginViewModel],
        marketplace_rows: &[PluginViewModel],
        view: &mut dyn PluginDetailsView,
    ) {
        if self.selected_row_id.is_some()
            && self.selected_row(installed_rows, marketplace_rows).is_none()
        {
            self.close_details(view);
        }
    }
}

pub fn selection_id(row: &PluginViewModel, view: PluginSourceView) -> String {
    plugin_selection_id(row, view)
}

pub fn use_plugin_details(active_view: PluginSourceView) -> PluginDetailsController {
    PluginDetailsController::new(active_view)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_client::src::composables::usePlugins::{PluginSummary, PluginViewModel};

    fn row(id: &str, installed_id: Option<&str>) -> PluginViewModel {
        PluginViewModel {
            id: id.into(),
            installedPlugin: installed_id.map(|installed_id| PluginSummary { id: installed_id.into(), ..Default::default() }),
            ..Default::default()
        }
    }

    #[derive(Default)]
    struct View {
        focused_header: usize,
        focused_rows: Vec<String>,
        focused_tab: usize,
    }

    impl PluginDetailsView for View {
        fn focus_details_header(&mut self) {
            self.focused_header += 1;
        }
        fn focus_plugin_row(&mut self, row_id: &str) {
            self.focused_rows.push(row_id.to_string());
        }
        fn focus_selected_tab(&mut self) {
            self.focused_tab += 1;
        }
    }

    #[core::prelude::v1::test]
    fn derives_selection_ids_per_view() {
        let installed_row = row("catalog-id", Some("installed-id"));
        assert_eq!(plugin_selection_id(&installed_row, PluginSourceView::Installed), "installed-id");
        assert_eq!(plugin_selection_id(&installed_row, PluginSourceView::Marketplace), "catalog-id");
        let custom = row("custom-id", None);
        assert_eq!(plugin_selection_id(&custom, PluginSourceView::Installed), "custom-id");
    }

    #[core::prelude::v1::test]
    fn opens_selects_reconciles_and_closes_with_focus_restore() {
        let installed = vec![row("catalog-a", Some("installed-a"))];
        let marketplace = vec![row("catalog-a", Some("installed-a")), row("catalog-b", None)];
        let mut controller = PluginDetailsController::new(PluginSourceView::Installed);
        let mut view = View::default();

        controller.open_details(&marketplace[0], &mut view, None);
        assert_eq!(controller.selected_row_id(), Some("installed-a"));
        assert_eq!(controller.selected_row(&installed, &marketplace).unwrap().id, "catalog-a");
        assert_eq!(view.focused_header, 1);

        controller.reconcile_selection(&[], &marketplace, &mut view);
        assert_eq!(controller.selected_row_id(), None);
        assert_eq!(view.focused_rows, vec!["catalog-a".to_string()]);

        let mut before_open_calls = 0;
        let mut callback = || before_open_calls += 1;
        controller.set_active_view(PluginSourceView::Marketplace);
        controller.open_details(&marketplace[1], &mut view, Some(&mut callback));
        assert_eq!(controller.selected_row_id(), Some("catalog-b"));
        assert_eq!(before_open_calls, 1);
        assert!(controller.selected_row(&installed, &marketplace).is_some());

        controller.close_details(&mut view);
        assert_eq!(controller.selected_row_id(), None);
        assert_eq!(view.focused_rows, vec!["catalog-a".to_string(), "catalog-b".to_string()]);

        controller.open_details(&marketplace[1], &mut view, None);
        controller.clear_details();
        assert_eq!(controller.selected_row_id(), None);
        controller.close_details(&mut view);
        assert_eq!(view.focused_rows, vec!["catalog-a".to_string(), "catalog-b".to_string(), "catalog-b".to_string()]);

        let mut empty_controller = PluginDetailsController::new(PluginSourceView::Marketplace);
        let mut empty_view = View::default();
        empty_controller.close_details(&mut empty_view);
        assert_eq!(empty_view.focused_tab, 1);
    }
}
