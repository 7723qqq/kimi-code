//! Port of `packages/app-components/src/settings/DefaultToolsSetting.vue` (41 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::packages::app_components::src::settings::useSettingsSubpage::{
    SettingsSubpage, SettingsSubpageScroller,
};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/settings/DefaultToolsSetting.vue";
pub const TS_LINES: usize = 41;

pub const TS_FUNCTIONS: &[&str] = &["isSubpageOpen", "confirmDiscard", "reset"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn is_subpage_open(page: Option<&str>) -> bool {
    page.is_some()
}

pub fn default_tools_setting_el(child: AnyElement, th: Theme) -> Div {
    let _ = th;
    div().w_full().child(child)
}

pub trait DefaultToolsSettingHost {
    fn panel_confirm_discard(&mut self) -> bool;
}

pub struct DesktopDefaultToolsSettingHost<'a> {
    pub panel: &'a mut super::default_tools_panel::DefaultToolsPanelState,
    pub host: &'a mut dyn super::default_tools_panel::DefaultToolsPanelHost,
    pub locale: crate::packages::app_i18n::src::i18n::Locale,
}

impl DefaultToolsSettingHost for DesktopDefaultToolsSettingHost<'_> {
    fn panel_confirm_discard(&mut self) -> bool { self.panel.confirm_discard(self.host, self.locale) }
}

#[derive(Clone, Debug, PartialEq)]
pub enum DefaultToolsSettingEvent {
    OpenChange(bool),
}

#[derive(Clone, Debug, PartialEq)]
pub struct DefaultToolsSettingState {
    pub page: SettingsSubpage<String>,
    pub panel_ref_connected: bool,
    pub events: Vec<DefaultToolsSettingEvent>,
    pub last_open_emitted: bool,
}

impl Default for DefaultToolsSettingState {
    fn default() -> Self {
        Self {
            page: SettingsSubpage::new(),
            panel_ref_connected: false,
            events: vec![DefaultToolsSettingEvent::OpenChange(false)],
            last_open_emitted: false,
        }
    }
}

impl DefaultToolsSettingState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn open(&self) -> bool {
        is_subpage_open(self.page.page.as_deref())
    }

    fn emit_watch_changes(&mut self) {
        let open = self.open();
        if open != self.last_open_emitted {
            self.last_open_emitted = open;
            self.events.push(DefaultToolsSettingEvent::OpenChange(open));
        }
    }

    pub fn open_page(&mut self, origin: Option<u64>) {
        self.page.open(
            "tools".to_string(),
            origin,
            None::<&mut dyn SettingsSubpageScroller>,
        );
        self.emit_watch_changes();
    }

    pub fn confirm_discard(&mut self, host: &mut dyn DefaultToolsSettingHost) -> bool {
        if !self.open() || !self.panel_ref_connected {
            return true;
        }
        host.panel_confirm_discard()
    }

    pub fn reset(&mut self) {
        self.page.reset();
        self.emit_watch_changes();
    }

    pub fn on_unmounted(&mut self) {
        self.events.push(DefaultToolsSettingEvent::OpenChange(false));
        self.last_open_emitted = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Host {
        confirm_result: bool,
        confirm_calls: usize,
    }

    impl DefaultToolsSettingHost for Host {
        fn panel_confirm_discard(&mut self) -> bool {
            self.confirm_calls += 1;
            self.confirm_result
        }
    }

    #[core::prelude::v1::test]
    fn tracks_default_tools_subpage_open_state() {
        assert!(!is_subpage_open(None));
        assert!(is_subpage_open(Some("tools")));
    }

    #[core::prelude::v1::test]
    fn opens_confirms_discards_resets_and_unmounts() {
        let mut host = Host { confirm_result: false, confirm_calls: 0 };
        let mut state = DefaultToolsSettingState::new();
        assert!(!state.open());
        assert!(state.confirm_discard(&mut host));
        assert_eq!(host.confirm_calls, 0);
        state.open_page(Some(7));
        assert!(state.open());
        assert!(state.events.contains(&DefaultToolsSettingEvent::OpenChange(true)));
        assert!(state.confirm_discard(&mut host));
        state.panel_ref_connected = true;
        assert!(!state.confirm_discard(&mut host));
        host.confirm_result = true;
        assert!(state.confirm_discard(&mut host));
        assert_eq!(host.confirm_calls, 2);
        state.reset();
        assert!(!state.open());
        assert!(state.events.contains(&DefaultToolsSettingEvent::OpenChange(false)));
        state.open_page(None);
        state.on_unmounted();
        assert_eq!(state.events.last(), Some(&DefaultToolsSettingEvent::OpenChange(false)));
    }
}
