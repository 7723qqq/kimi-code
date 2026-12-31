//! Port of `packages/app-components/src/settings/SettingsSubpage.vue` (109 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/settings/SettingsSubpage.vue";
pub const TS_LINES: usize = 109;

pub const TS_FUNCTIONS: &[&str] = &["onKeydown", "backTarget"];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn should_go_back_on_key(key: &str, default_prevented: bool, is_ime: bool) -> bool {
    key == "Escape" && !default_prevented && !is_ime
}

pub fn settings_subpage_el(props: &SettingsSubpageProps, body: AnyElement, th: Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().text_size(px(11.)).text_color(th.faint).child(props.parent_title.clone()))
                .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(th.text_strong).child(props.title.clone())),
        )
        .child(body)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SettingsSubpageProps {
    pub parent_title: String,
    pub title: String,
    pub description: Option<String>,
    pub fit: bool,
}

pub trait SettingsSubpageHost {
    fn header(&mut self) -> Option<u64>;
    fn fit(&mut self);
    fn release(&mut self);
}

pub struct DesktopSettingsSubpageHost<'a> {
    pub header_target: Option<u64>,
    pub fit_panel: &'a mut dyn FnMut(),
    pub release_panel: &'a mut dyn FnMut(),
}

impl SettingsSubpageHost for DesktopSettingsSubpageHost<'_> {
    fn header(&mut self) -> Option<u64> { self.header_target }
    fn fit(&mut self) { (self.fit_panel)(); }
    fn release(&mut self) { (self.release_panel)(); }
}

#[derive(Clone, Debug, PartialEq)]
pub enum SettingsSubpageEvent {
    Back,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SettingsSubpageState {
    pub props: SettingsSubpageProps,
    pub back_target: Option<u64>,
    pub back_focused: bool,
    pub events: Vec<SettingsSubpageEvent>,
    pub mounted: bool,
}

impl Default for SettingsSubpageState {
    fn default() -> Self {
        Self::new(SettingsSubpageProps::default())
    }
}

impl SettingsSubpageState {
    pub fn new(props: SettingsSubpageProps) -> Self {
        Self {
            props,
            back_target: None,
            back_focused: false,
            events: Vec::new(),
            mounted: false,
        }
    }

    pub fn sync_props(&mut self, host: &mut dyn SettingsSubpageHost, props: SettingsSubpageProps) {
        self.props = props;
        self.back_target = host.header();
    }

    pub fn on_mounted(&mut self, host: &mut dyn SettingsSubpageHost) {
        self.mounted = true;
        self.back_target = host.header();
        if self.props.fit {
            host.fit();
        }
        self.back_focused = true;
    }

    pub fn on_keydown(&mut self, key: &str, default_prevented: bool, is_ime: bool) -> bool {
        if !should_go_back_on_key(key, default_prevented, is_ime) {
            return false;
        }
        self.events.push(SettingsSubpageEvent::Back);
        true
    }

    pub fn on_before_unmount(&mut self, host: &mut dyn SettingsSubpageHost) {
        host.release();
        self.mounted = false;
        self.back_focused = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Host {
        header: Option<u64>,
        fit_calls: usize,
        release_calls: usize,
    }

    impl SettingsSubpageHost for Host {
        fn header(&mut self) -> Option<u64> {
            self.header
        }
        fn fit(&mut self) {
            self.fit_calls += 1;
        }
        fn release(&mut self) {
            self.release_calls += 1;
        }
    }

    #[core::prelude::v1::test]
    fn triggers_back_on_unhandled_non_ime_escape() {
        assert!(should_go_back_on_key("Escape", false, false));
        assert!(!should_go_back_on_key("Escape", true, false));
        assert!(!should_go_back_on_key("Escape", false, true));
        assert!(!should_go_back_on_key("Enter", false, false));
    }

    #[core::prelude::v1::test]
    fn mounts_fits_focuses_back_handles_escape_and_releases() {
        let mut host = Host { header: Some(42), ..Host::default() };
        let props = SettingsSubpageProps {
            parent_title: "Parent".into(),
            title: "Title".into(),
            description: Some("Desc".into()),
            fit: true,
        };
        let mut state = SettingsSubpageState::new(SettingsSubpageProps::default());
        state.sync_props(&mut host, props);
        assert_eq!(state.back_target, Some(42));
        state.on_mounted(&mut host);
        assert_eq!(host.fit_calls, 1);
        assert!(state.back_focused);
        assert!(!state.on_keydown("Escape", false, true));
        assert!(state.on_keydown("Escape", false, false));
        assert_eq!(state.events, vec![SettingsSubpageEvent::Back]);
        assert!(!state.on_keydown("Enter", false, false));
        state.on_before_unmount(&mut host);
        assert_eq!(host.release_calls, 1);
        assert!(!state.mounted);
    }
}
