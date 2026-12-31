//! Port of `packages/app-components/src/extensions/plugins/AddPluginDialog.vue` (93 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_i18n::src::i18n::Locale;
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/extensions/plugins/AddPluginDialog.vue";
pub const TS_LINES: usize = 93;

pub const TS_FUNCTIONS: &[&str] = &["canSubmit", "submit"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub const CUSTOM_INSTALL_ROW_ID: &str = "__custom_install__";

pub fn can_submit(source: &str, busy: bool) -> bool {
    !busy && !source.trim().is_empty()
}

pub fn add_plugin_dialog_el(
    source: &str,
    busy: bool,
    error: Option<&str>,
    th: Theme,
    footer_actions: Vec<AnyElement>,
) -> Div {
    let mut card = div()
        .rounded(px(18.))
        .shadow(crate::packages::app_ui::src::theme::sheet_shadow())
        .border(px(1.))
        .border_color(th.line)
        .bg(th.surface)
        .p(px(16.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            div()
                .rounded(px(8.))
                .border(px(1.))
                .border_color(if can_submit(source, busy) { th.accent } else { th.line })
                .bg(th.sunken)
                .px(px(10.))
                .py(px(6.))
                .text_size(px(12.))
                .text_color(if source.is_empty() { th.faint } else { th.text })
                .child(if source.is_empty() { "https://github.com/..." } else { source }.to_string()),
        );
    if let Some(err) = error.filter(|s| !s.is_empty()) {
        card = card.child(div().text_size(px(11.)).text_color(th.danger).child(err.to_string()));
    }
    if !footer_actions.is_empty() {
        let mut foot = div().flex().flex_row().justify_end().gap(px(8.));
        for act in footer_actions {
            foot = foot.child(act);
        }
        card = card.child(foot);
    }
    card
}

#[derive(Clone, Debug, PartialEq)]
pub enum AddPluginDialogEvent {
    Close,
    Installed,
}

pub trait AddPluginDialogHost {
    fn busy(&self) -> bool;
    fn row_error(&self) -> Option<String>;
    fn install_source(&mut self, source: &str);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopAddPluginDialogHost {
    pub is_busy: bool,
    pub error: Option<String>,
    pub last_source: Option<String>,
}

impl AddPluginDialogHost for DesktopAddPluginDialogHost {
    fn busy(&self) -> bool { self.is_busy }
    fn row_error(&self) -> Option<String> { self.error.clone() }
    fn install_source(&mut self, source: &str) { self.last_source = Some(source.to_string()); }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AddPluginDialogState {
    pub open: bool,
    pub source: String,
    pub events: Vec<AddPluginDialogEvent>,
}

impl Default for AddPluginDialogState {
    fn default() -> Self {
        Self {
            open: false,
            source: String::new(),
            events: Vec::new(),
        }
    }
}

impl AddPluginDialogState {
    pub fn new(open: bool) -> Self {
        Self { open, ..Self::default() }
    }

    pub fn sync_open(&mut self, open: bool) {
        self.open = open;
    }

    pub fn busy(&self, host: &dyn AddPluginDialogHost) -> bool {
        host.busy()
    }

    pub fn error(&self, host: &dyn AddPluginDialogHost, locale: Locale) -> Option<String> {
        host.row_error()
            .map(|raw| Desktop::plugin_error_message(&raw, locale))
    }

    pub fn can_submit(&self, host: &dyn AddPluginDialogHost) -> bool {
        can_submit(&self.source, host.busy())
    }

    pub fn set_source(&mut self, source: &str) {
        self.source = source.to_string();
    }

    pub fn submit(&mut self, host: &mut dyn AddPluginDialogHost) -> bool {
        let value = self.source.trim().to_string();
        if value.is_empty() || host.busy() {
            return false;
        }
        host.install_source(&value);
        if host.row_error().is_none() {
            self.source.clear();
            self.events.push(AddPluginDialogEvent::Installed);
            return true;
        }
        false
    }

    pub fn close(&mut self) {
        self.events.push(AddPluginDialogEvent::Close);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Host {
        busy: bool,
        error: Option<String>,
        installed: Vec<String>,
    }

    impl AddPluginDialogHost for Host {
        fn busy(&self) -> bool {
            self.busy
        }
        fn row_error(&self) -> Option<String> {
            self.error.clone()
        }
        fn install_source(&mut self, source: &str) {
            self.installed.push(source.to_string());
            if source == "bad" {
                self.error = Some("cannot install".into());
            }
        }
    }

    #[core::prelude::v1::test]
    fn gates_custom_plugin_install_submit() {
        assert!(can_submit("owner/repo", false));
        assert!(!can_submit("  ", false));
        assert!(!can_submit("owner/repo", true));
    }

    #[core::prelude::v1::test]
    fn submits_clears_on_success_and_surfaces_errors() {
        let mut host = Host { busy: false, error: None, installed: Vec::new() };
        let mut state = AddPluginDialogState::new(true);
        state.set_source("  owner/repo  ");
        assert!(state.can_submit(&host));
        assert!(state.submit(&mut host));
        assert_eq!(host.installed, vec!["owner/repo".to_string()]);
        assert_eq!(state.source, "");
        assert_eq!(state.events, vec![AddPluginDialogEvent::Installed]);

        state.set_source("bad");
        assert!(!state.submit(&mut host));
        assert_eq!(state.source, "bad");
        assert_eq!(state.error(&host, Locale::En).as_deref(), Some("cannot install"));
        host.busy = true;
        assert!(!state.submit(&mut host));
        state.close();
        assert_eq!(state.events.last(), Some(&AddPluginDialogEvent::Close));
    }
}
