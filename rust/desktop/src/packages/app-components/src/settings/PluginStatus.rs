//! Port of `packages/app-components/src/extensions/plugins/PluginStatus.vue` (66 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use std::collections::HashMap;

use crate::packages::app_client::src::composables::usePlugins::PluginViewModel;
use crate::packages::app_i18n::src::i18n::Locale;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/extensions/plugins/PluginStatus.vue";
pub const TS_LINES: usize = 66;

pub const TS_FUNCTIONS: &[&str] = &["isVisible", "error"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn is_visible(
    capability_unavailable: bool,
    cloud_only: bool,
    supported: bool,
    has_error: bool,
) -> bool {
    capability_unavailable || cloud_only || !supported || has_error
}

pub fn plugin_status_el(message: &str, is_error: bool, th: Theme) -> Div {
    if message.is_empty() {
        return div();
    }
    div()
        .rounded(px(6.))
        .bg(if is_error { th.danger_soft } else { th.warning_soft })
        .px(px(8.))
        .py(px(4.))
        .text_size(px(11.))
        .text_color(if is_error { th.danger } else { th.warning })
        .child(message.to_string())
}

#[derive(Clone, Debug, PartialEq)]
pub struct PluginStatusState {
    pub row: PluginViewModel,
    pub row_errors: HashMap<String, String>,
    pub locale: Locale,
}

impl PluginStatusState {
    pub fn new(row: PluginViewModel, row_errors: HashMap<String, String>, locale: Locale) -> Self {
        Self { row, row_errors, locale }
    }

    pub fn sync(&mut self, row: PluginViewModel, row_errors: HashMap<String, String>) {
        self.row = row;
        self.row_errors = row_errors;
    }

    pub fn raw_error(&self) -> Option<String> {
        if let Some(error) = self.row_errors.get(&self.row.installId) {
            return Some(error.clone());
        }
        if let Some(installed) = self.row.installedPlugin.as_ref() {
            if let Some(error) = self.row_errors.get(&installed.id) {
                return Some(error.clone());
            }
        }
        self.row
            .capability
            .as_ref()
            .and_then(|capability| capability.install.error.clone())
    }

    pub fn error(&self) -> Option<String> {
        self.raw_error()
            .filter(|raw| !raw.is_empty())
            .map(|raw| Desktop::plugin_error_message(&raw, self.locale))
    }

    pub fn is_visible(&self) -> bool {
        let supported = self
            .row
            .capability
            .as_ref()
            .map(|capability| capability.supported)
            != Some(false);
        is_visible(
            self.row.capabilityUnavailable,
            self.row.cloudOnly,
            supported,
            self.error().is_some(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_client::src::composables::usePlugins::{
        CapabilityInstall, CapabilityStatus, PluginSummary,
    };

    #[core::prelude::v1::test]
    fn hides_status_banner_when_plugin_is_healthy_and_supported() {
        assert!(!is_visible(false, false, true, false));
        assert!(is_visible(true, false, true, false));
        assert!(is_visible(false, true, true, false));
        assert!(is_visible(false, false, false, false));
        assert!(is_visible(false, false, true, true));
    }

    #[core::prelude::v1::test]
    fn chooses_install_error_by_priority_and_formats_it() {
        let mut errors = HashMap::new();
        errors.insert("p1".to_string(), "install key error".to_string());
        errors.insert("installed-p1".to_string(), "installed error".to_string());
        let row = PluginViewModel {
            id: "p1".into(),
            installId: "p1".into(),
            installedPlugin: Some(PluginSummary {
                id: "installed-p1".into(),
                ..Default::default()
            }),
            capability: Some(CapabilityStatus {
                supported: true,
                install: CapabilityInstall {
                    error: Some("capability error".into()),
                    ..Default::default()
                },
                ..Default::default()
            }),
            ..Default::default()
        };
        let mut state = PluginStatusState::new(row.clone(), errors.clone(), Locale::En);
        assert_eq!(state.raw_error().as_deref(), Some("install key error"));
        assert_eq!(state.error().as_deref(), Some("install key error"));
        assert!(state.is_visible());

        errors.remove("p1");
        state.sync(row.clone(), errors.clone());
        assert_eq!(state.raw_error().as_deref(), Some("installed error"));
        errors.remove("installed-p1");
        state.sync(row.clone(), errors);
        assert_eq!(state.raw_error().as_deref(), Some("capability error"));

        let mut healthy = row;
        healthy.capability = None;
        let clean = PluginStatusState::new(healthy, HashMap::new(), Locale::En);
        assert!(!clean.is_visible());
        assert_eq!(clean.error(), None);
    }
}
