//! Port of `apps/desktop/src/renderer/internal-page/useInternalPage.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use super::internal_page::{parse_internal_page, InternalPage, NewSessionOptions};

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/internal-page/useInternalPage.ts";
pub const TS_LINES: usize = 71;

pub const INTERNAL_PAGE_KEY: &str = "symbol:internal-page";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InternalPluginsTarget {
    View(String),
    PluginId(String),
}

pub trait InternalPageHandler {
    fn signed_in(&self) -> bool;
    fn open_login(&mut self);
    fn open_settings(&mut self, tab: &str);
    fn open_plugins(&mut self, target: InternalPluginsTarget);
    fn open_new_session(&mut self, options: &NewSessionOptions);
}

pub struct InternalPageNavigator<H: InternalPageHandler> {
    handlers: H,
}

impl<H: InternalPageHandler> InternalPageNavigator<H> {
    pub fn new(handlers: H) -> Self {
        Self { handlers }
    }

    pub fn handlers(&self) -> &H {
        &self.handlers
    }

    pub fn handlers_mut(&mut self) -> &mut H {
        &mut self.handlers
    }

    fn openable(&self, link: &str) -> Option<InternalPage> {
        let page = parse_internal_page(link)?;
        if matches!(page, InternalPage::Login) && self.handlers.signed_in() {
            return None;
        }
        Some(page)
    }

    pub fn can_open(&self, link: &str) -> bool {
        self.openable(link).is_some()
    }

    pub fn open(&mut self, link: &str) -> bool {
        let Some(page) = self.openable(link) else { return false };
        match page {
            InternalPage::Login => self.handlers.open_login(),
            InternalPage::Settings { tab } => self.handlers.open_settings(&tab),
            InternalPage::Plugins { view } => self.handlers.open_plugins(InternalPluginsTarget::View(view)),
            InternalPage::PluginDetail { plugin_id } => {
                self.handlers.open_plugins(InternalPluginsTarget::PluginId(plugin_id));
            }
            InternalPage::NewSession(options) => self.handlers.open_new_session(&options),
        }
        true
    }
}

pub fn provide_internal_page<H: InternalPageHandler>(handlers: H) -> InternalPageNavigator<H> {
    create_internal_page_navigator(handlers)
}

pub fn use_internal_page<H: InternalPageHandler>(handlers: H) -> InternalPageNavigator<H> {
    create_internal_page_navigator(handlers)
}

pub fn create_internal_page_navigator<H: InternalPageHandler>(handlers: H) -> InternalPageNavigator<H> {
    InternalPageNavigator::new(handlers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct RecordingHandler {
        signed_in: bool,
        login: usize,
        settings: Vec<String>,
        plugins: Vec<InternalPluginsTarget>,
        new_sessions: Vec<NewSessionOptions>,
    }

    impl InternalPageHandler for RecordingHandler {
        fn signed_in(&self) -> bool {
            self.signed_in
        }
        fn open_login(&mut self) {
            self.login += 1;
        }
        fn open_settings(&mut self, tab: &str) {
            self.settings.push(tab.to_string());
        }
        fn open_plugins(&mut self, target: InternalPluginsTarget) {
            self.plugins.push(target);
        }
        fn open_new_session(&mut self, options: &NewSessionOptions) {
            self.new_sessions.push(options.clone());
        }
    }

    #[core::prelude::v1::test]
    fn opens_each_kind_through_handlers() {
        let mut navigator = create_internal_page_navigator(RecordingHandler::default());
        assert!(navigator.open("auth/login"));
        assert!(navigator.open("settings/lab"));
        assert!(navigator.open("plugins/installed"));
        assert!(navigator.open("plugins/detail?id=kimi-cu"));
        assert!(navigator.open("sessions/new?prompt=hi&skill_id=code-review"));
        let h = navigator.handlers();
        assert_eq!(h.login, 1);
        assert_eq!(h.settings, vec!["lab".to_string()]);
        assert_eq!(
            h.plugins,
            vec![
                InternalPluginsTarget::View("installed".to_string()),
                InternalPluginsTarget::PluginId("kimi-cu".to_string()),
            ]
        );
        assert_eq!(
            h.new_sessions,
            vec![NewSessionOptions { prompt: Some("hi".into()), skill_id: Some("code-review".into()), ..Default::default() }]
        );
    }

    #[core::prelude::v1::test]
    fn refuses_unknown_and_signed_in_login() {
        let navigator = create_internal_page_navigator(RecordingHandler::default());
        assert!(!navigator.can_open("settings/unknown"));
        let mut navigator = navigator;
        assert!(!navigator.open("settings/unknown"));
        let mut navigator = create_internal_page_navigator(RecordingHandler { signed_in: true, ..Default::default() });
        assert!(!navigator.can_open("auth/login"));
        assert!(!navigator.open("auth/login"));
        assert!(navigator.can_open("settings/account"));
    }
}
