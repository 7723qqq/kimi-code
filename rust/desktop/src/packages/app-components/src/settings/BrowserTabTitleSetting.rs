//! Port of `packages/app-components/src/settings/BrowserTabTitleSetting.vue` (380 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use serde_json::{json, Value};

use crate::packages::app_client::src::composables::useBrowserTabTitle::{
    move_segment, toggle_segment,
};
use crate::packages::app_client::src::composables::useDocumentTitle::format_document_title;
use crate::packages::app_core::src::lib::storage::{
    format_browser_tab_title_mode, BrowserTabTitleSegment, BrowserTabTitleToken,
};
use crate::packages::app_i18n::src::i18n::{t, Locale};
use crate::prelude::*;

pub const TS_SOURCE: &str = "packages/app-components/src/settings/BrowserTabTitleSetting.vue";
pub const TS_LINES: usize = 380;

pub const TS_FUNCTIONS: &[&str] = &[
    "reportChanged",
    "applyMove",
    "applyToggle",
    "onChipPointerDown",
    "onChipClick",
    "onChipKeydown",
    "tokenLabel",
];

pub const TS_EXPORTS: &[(&str, &str)] = &[];

pub fn segment_key(segments: &[(&str, bool)]) -> String {
    segments
        .iter()
        .map(|(id, on)| format!("{id}:{}", u8::from(*on)))
        .collect::<Vec<_>>()
        .join(",")
}

pub fn browser_tab_title_setting_el(preview: &str, th: Theme) -> Div {
    div()
        .rounded(px(8.))
        .border(px(1.))
        .border_color(th.line)
        .bg(th.sunken)
        .px(px(10.))
        .py(px(6.))
        .text_size(px(12.))
        .text_color(th.text)
        .child(preview.to_string())
}

fn segments_key(segments: &[BrowserTabTitleSegment]) -> String {
    segments
        .iter()
        .map(|segment| {
            let id = match segment.id {
                BrowserTabTitleToken::Workspace => "workspace",
                BrowserTabTitleToken::Session => "session",
            };
            format!("{id}:{}", u8::from(segment.enabled))
        })
        .collect::<Vec<_>>()
        .join(",")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChipKeyAction {
    None,
    MoveLeft,
    MoveRight,
    Toggle,
}

pub fn chip_key_action(key: &str, index: usize, count: usize) -> ChipKeyAction {
    if key == "ArrowLeft" && index > 0 {
        ChipKeyAction::MoveLeft
    } else if key == "ArrowRight" && index + 1 < count {
        ChipKeyAction::MoveRight
    } else if key == " " || key == "Enter" {
        ChipKeyAction::Toggle
    } else {
        ChipKeyAction::None
    }
}

pub trait BrowserTabTitleSettingHost {
    fn segments(&self) -> Vec<BrowserTabTitleSegment>;
    fn set_segments(&mut self, segments: Vec<BrowserTabTitleSegment>);
    fn visible_workspace_root(&self) -> Option<String>;
    fn visible_workspace_name(&self) -> Option<String>;
    fn active_session_title(&self) -> Option<String>;
    fn web_title(&self) -> String;
}

#[derive(Clone, Debug, Default)]
pub struct DesktopBrowserTabTitleSettingHost {
    pub segments_list: Vec<BrowserTabTitleSegment>,
    pub title: String,
}

impl BrowserTabTitleSettingHost for DesktopBrowserTabTitleSettingHost {
    fn segments(&self) -> Vec<BrowserTabTitleSegment> { self.segments_list.clone() }
    fn set_segments(&mut self, segments: Vec<BrowserTabTitleSegment>) { self.segments_list = segments; }
    fn visible_workspace_root(&self) -> Option<String> { None }
    fn visible_workspace_name(&self) -> Option<String> { None }
    fn active_session_title(&self) -> Option<String> { None }
    fn web_title(&self) -> String { self.title.clone() }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserTabTitleSettingState {
    pub segments: Vec<BrowserTabTitleSegment>,
    pub source_panel: String,
    pub locale: Locale,
    pub sample_workspace_root: String,
    pub sample_workspace_name: Option<String>,
    pub sample_session_title: String,
    pub web_title: String,
    pub tracked: Vec<(String, Value)>,
}

impl BrowserTabTitleSettingState {
    pub fn new(source_panel: &str, locale: Locale) -> Self {
        Self {
            segments: Vec::new(),
            source_panel: source_panel.to_string(),
            locale,
            sample_workspace_root: "/work/kimi-code-app".to_string(),
            sample_workspace_name: None,
            sample_session_title: String::new(),
            web_title: String::new(),
            tracked: Vec::new(),
        }
    }

    pub fn sync(&mut self, host: &dyn BrowserTabTitleSettingHost) {
        self.segments = host.segments();
        self.sample_workspace_root = host
            .visible_workspace_root()
            .filter(|root| !root.is_empty())
            .unwrap_or_else(|| "/work/kimi-code-app".to_string());
        self.sample_workspace_name = host.visible_workspace_name().filter(|name| !name.is_empty());
        self.sample_session_title = host
            .active_session_title()
            .map(|title| title.trim().to_string())
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| t(self.locale, "settings.fontPreviewUiSessionOne").to_string());
        self.web_title = host.web_title();
    }

    pub fn on_mounted(&mut self, host: &dyn BrowserTabTitleSettingHost) {
        self.sync(host);
    }

    pub fn preview_title(&self) -> String {
        format_document_title(
            &self.web_title,
            Some(&self.sample_workspace_root),
            &self.sample_session_title,
            Some(&self.segments),
            self.sample_workspace_name.as_deref(),
        )
    }

    fn report_changed(&mut self) {
        self.tracked.push((
            "settings_changed".to_string(),
            json!({
                "key": "browser-tab-title",
                "value": format_browser_tab_title_mode(&self.segments),
                "source_panel": self.source_panel,
            }),
        ));
    }

    pub fn apply_move(
        &mut self,
        host: &mut dyn BrowserTabTitleSettingHost,
        id: BrowserTabTitleToken,
        to: usize,
    ) -> bool {
        let before = segments_key(&self.segments);
        let Some(next) = move_segment(&self.segments, id, to as i64) else {
            return false;
        };
        host.set_segments(next.clone());
        self.segments = next;
        let after = segments_key(&self.segments);
        if after != before {
            self.report_changed();
            return true;
        }
        false
    }

    pub fn apply_toggle(
        &mut self,
        host: &mut dyn BrowserTabTitleSettingHost,
        id: BrowserTabTitleToken,
    ) {
        let next = toggle_segment(&self.segments, id);
        host.set_segments(next.clone());
        self.segments = next;
        self.report_changed();
    }

    pub fn on_chip_click(
        &mut self,
        host: &mut dyn BrowserTabTitleSettingHost,
        id: BrowserTabTitleToken,
        drag_consumed_click: bool,
    ) -> bool {
        if drag_consumed_click {
            return false;
        }
        self.apply_toggle(host, id);
        true
    }

    pub fn on_chip_keydown(
        &mut self,
        host: &mut dyn BrowserTabTitleSettingHost,
        id: BrowserTabTitleToken,
        index: usize,
        key: &str,
    ) -> bool {
        match chip_key_action(key, index, self.segments.len()) {
            ChipKeyAction::MoveLeft => self.apply_move(host, id, index.saturating_sub(1)),
            ChipKeyAction::MoveRight => self.apply_move(host, id, index + 1),
            ChipKeyAction::Toggle => {
                self.apply_toggle(host, id);
                true
            }
            ChipKeyAction::None => false,
        }
    }

    pub fn token_label(&self, id: BrowserTabTitleToken) -> String {
        let key = match id {
            BrowserTabTitleToken::Workspace => "settings.browserTabTokenProject",
            BrowserTabTitleToken::Session => "settings.browserTabTokenSession",
        };
        t(self.locale, key).to_string()
    }

    pub fn on_chip_pointer_down(&mut self, index: usize) -> Option<usize> {
        Some(index)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::packages::app_core::src::lib::storage::default_browser_tab_title_segments;

    struct Host {
        segments: Vec<BrowserTabTitleSegment>,
        root: Option<String>,
        name: Option<String>,
        session: Option<String>,
        web: String,
        writes: Vec<Vec<BrowserTabTitleSegment>>,
    }

    impl Default for Host {
        fn default() -> Self {
            Self {
                segments: default_browser_tab_title_segments(),
                root: None,
                name: None,
                session: None,
                web: String::new(),
                writes: Vec::new(),
            }
        }
    }

    impl BrowserTabTitleSettingHost for Host {
        fn segments(&self) -> Vec<BrowserTabTitleSegment> {
            self.segments.clone()
        }
        fn set_segments(&mut self, segments: Vec<BrowserTabTitleSegment>) {
            self.segments = segments.clone();
            self.writes.push(segments);
        }
        fn visible_workspace_root(&self) -> Option<String> {
            self.root.clone()
        }
        fn visible_workspace_name(&self) -> Option<String> {
            self.name.clone()
        }
        fn active_session_title(&self) -> Option<String> {
            self.session.clone()
        }
        fn web_title(&self) -> String {
            self.web.clone()
        }
    }

    #[core::prelude::v1::test]
    fn encodes_segment_order_and_handles_chip_keyboard_navigation() {
        assert_eq!(segment_key(&[("ws", true), ("session", false)]), "ws:1,session:0");
        assert_eq!(chip_key_action("ArrowLeft", 0, 3), ChipKeyAction::None);
        assert_eq!(chip_key_action("ArrowLeft", 1, 3), ChipKeyAction::MoveLeft);
        assert_eq!(chip_key_action("ArrowRight", 2, 3), ChipKeyAction::None);
        assert_eq!(chip_key_action("ArrowRight", 1, 3), ChipKeyAction::MoveRight);
        assert_eq!(chip_key_action("Enter", 0, 3), ChipKeyAction::Toggle);
    }

    #[core::prelude::v1::test]
    fn builds_preview_title_from_workspace_session_and_segments() {
        let mut host = Host {
            root: Some("/home/me/project".into()),
            name: Some("My Project".into()),
            session: Some("Fix bug".into()),
            web: String::new(),
            ..Host::default()
        };
        let mut state = BrowserTabTitleSettingState::new("settings", Locale::En);
        state.on_mounted(&host);
        assert_eq!(state.sample_workspace_root, "/home/me/project");
        assert_eq!(state.preview_title(), "My Project · Fix bug");
        host.session = None;
        state.sync(&host);
        assert_eq!(
            state.sample_session_title,
            t(Locale::En, "settings.fontPreviewUiSessionOne")
        );
        assert_eq!(
            state.token_label(BrowserTabTitleToken::Workspace),
            t(Locale::En, "settings.browserTabTokenProject")
        );
        assert_eq!(
            state.token_label(BrowserTabTitleToken::Session),
            t(Locale::En, "settings.browserTabTokenSession")
        );
    }

    #[core::prelude::v1::test]
    fn toggles_reorders_tracks_changes_and_handles_drag_click() {
        let mut host = Host::default();
        let mut state = BrowserTabTitleSettingState::new("mobile_settings", Locale::En);
        state.on_mounted(&host);
        assert_eq!(state.segments.len(), 2);
        let first = state.segments[0].id;
        assert!(state.on_chip_click(&mut host, first, false));
        assert!(!state.segments[0].enabled);
        assert_eq!(host.writes.len(), 1);
        assert_eq!(state.tracked.last().unwrap().1["value"], json!("session"));
        assert_eq!(state.tracked.last().unwrap().1["source_panel"], json!("mobile_settings"));
        assert!(!state.on_chip_click(&mut host, first, true));

        let second = state.segments[1].id;
        assert!(state.on_chip_keydown(&mut host, second, 1, "ArrowLeft"));
        assert_eq!(state.segments[0].id, second);
        assert_eq!(state.tracked.len(), 2);
        assert!(!state.on_chip_keydown(&mut host, second, 0, "ArrowLeft"));
        assert!(state.on_chip_keydown(&mut host, second, 0, " "));
        assert_eq!(state.tracked.len(), 3);
        assert!(!state.on_chip_keydown(&mut host, second, 0, "x"));
    }
}
