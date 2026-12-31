//! Port of `apps/desktop/src/renderer/components/dialogs/ScreenshotGuidanceDialog.vue` (214 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/dialogs/ScreenshotGuidanceDialog.vue";
pub const TS_LINES: usize = 214;

pub const TS_FUNCTIONS: &[&str] = &["titleKey", "primaryAction", "primaryLabelKey", "statusKey"];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GuidanceView {
    pub capture_id: String,
    pub platform: String,
    pub kind: String,
    pub phase: String,
    pub settings_opened: bool,
    pub can_request: bool,
    pub can_reveal_app: bool,
    pub notice: Option<String>,
}

fn desktop_bridge(available: bool) -> bool {
    available
}

pub fn act(guide: &GuidanceView) -> &'static str {
    primary_action(guide)
}

pub fn title_key(
    guide: &GuidanceView,
    restart_confirmation: bool,
    help_open: bool,
) -> &'static str {
    if restart_confirmation {
        "screenshot.guidance.restartTitle"
    } else if guide.phase == "ready" {
        "screenshot.guidance.readyTitle"
    } else if help_open {
        "screenshot.guidance.helpTitle"
    } else if guide.kind == "capture" {
        "screenshot.guidance.captureTitle"
    } else {
        "screenshot.guidance.permissionTitle"
    }
}

pub fn primary_action(guide: &GuidanceView) -> &'static str {
    if guide.phase == "ready" {
        return "continue";
    }
    if guide.platform != "darwin"
        || guide.kind == "capture"
        || guide.settings_opened
        || guide.phase == "checking"
    {
        return "check";
    }
    if guide.can_request { "request" } else { "settings" }
}

pub fn primary_label_key(guide: &GuidanceView) -> &'static str {
    if guide.phase == "checking" {
        return "screenshot.guidance.checking";
    }
    match primary_action(guide) {
        "continue" => "screenshot.guidance.continue",
        "request" => "screenshot.guidance.request",
        "settings" => "screenshot.guidance.settings",
        _ if guide.platform == "darwin" && guide.kind == "permission" => {
            "screenshot.guidance.check"
        }
        _ => "screenshot.guidance.retry",
    }
}

pub fn status_key(guide: &GuidanceView, action_failed: bool) -> Option<&'static str> {
    if action_failed {
        return Some("screenshot.guidance.actionFailed");
    }
    match guide.notice.as_deref() {
        Some("settings-failed") => Some("screenshot.guidance.settingsFailed"),
        Some("not-ready") if guide.kind == "permission" => Some("screenshot.guidance.blocked"),
        Some("not-ready") => Some("screenshot.guidance.unavailable"),
        _ => None,
    }
}


use crate::packages::app_i18n::src::i18n::Locale;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScreenshotGuidanceEvent {
    Action { capture_id: String, action: String },
    Cancel { capture_id: String },
    SetLocale(String),
}

#[derive(Clone, Debug)]
pub struct ScreenshotGuidanceDialogState {
    pub guide: Option<GuidanceView>,
    pub restart_confirmation: bool,
    pub help_open: bool,
    pub hidden: bool,
    pub action_failed: bool,
    pub busy: bool,
    pub disposed: bool,
    pub listener_registered: bool,
    pub locale: Locale,
    pub events: Vec<ScreenshotGuidanceEvent>,
}

impl Default for ScreenshotGuidanceDialogState {
    fn default() -> Self {
        Self {
            guide: None,
            restart_confirmation: false,
            help_open: false,
            hidden: false,
            action_failed: false,
            busy: false,
            disposed: false,
            listener_registered: false,
            locale: Locale::En,
            events: Vec::new(),
        }
    }
}

impl ScreenshotGuidanceDialogState {
    pub fn title_key(&self) -> &'static str {
        match self.guide.as_ref() {
            Some(guide) => title_key(guide, self.restart_confirmation, self.help_open),
            None => "screenshot.guidance.permissionTitle",
        }
    }

    pub fn primary_action(&self) -> &'static str {
        match self.guide.as_ref() {
            Some(guide) => primary_action(guide),
            None => "check",
        }
    }

    pub fn primary_label_key(&self) -> &'static str {
        match self.guide.as_ref() {
            Some(guide) => primary_label_key(guide),
            None => "screenshot.guidance.check",
        }
    }

    pub fn status_key(&self) -> Option<&'static str> {
        self.guide
            .as_ref()
            .and_then(|guide| status_key(guide, self.action_failed))
    }

    pub fn receive(&mut self, value: Option<GuidanceView>) -> bool {
        if self.disposed {
            return false;
        }
        let same_capture = self
            .guide
            .as_ref()
            .map(|current| current.capture_id.as_str())
            == value.as_ref().map(|next| next.capture_id.as_str());
        if !same_capture {
            self.hidden = false;
            self.restart_confirmation = false;
            self.help_open = false;
            self.action_failed = false;
        }
        self.guide = value;
        true
    }

    pub fn begin_action(&mut self, action: &str, has_bridge: bool, is_cancel: bool) -> Option<(String, String)> {
        let current = self.guide.as_ref()?.clone();
        if !has_bridge || (self.busy && !is_cancel) {
            return None;
        }
        self.busy = true;
        self.action_failed = false;
        if action == "continue" {
            self.hidden = true;
        }
        self.events.push(ScreenshotGuidanceEvent::Action {
            capture_id: current.capture_id.clone(),
            action: action.to_string(),
        });
        Some((current.capture_id, action.to_string()))
    }

    pub fn finish_action(&mut self, capture_id: &str, ok: bool) {
        self.busy = false;
        if !ok {
            let same = self
                .guide
                .as_ref()
                .is_some_and(|guide| guide.capture_id == capture_id);
            if same {
                self.action_failed = true;
                self.hidden = false;
            }
        }
    }

    pub fn on_keydown(&mut self, key: &str, is_composing: bool) -> bool {
        if self.guide.is_none() || self.hidden || key != "Escape" || is_composing {
            return false;
        }
        self.begin_action("cancel", true, true).is_some()
    }

    pub fn on_mounted(&mut self) {
        self.listener_registered = true;
    }

    pub fn on_before_unmount(&mut self) {
        self.listener_registered = false;
        self.disposed = true;
        if let Some(guide) = self.guide.as_ref() {
            self.events.push(ScreenshotGuidanceEvent::Cancel {
                capture_id: guide.capture_id.clone(),
            });
        }
    }
}

pub fn screenshot_guidance_dialog_el(state: &ScreenshotGuidanceDialogState) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    if state.guide.is_none() || state.hidden {
        return div().into_any_element();
    }
    let th = crate::packages::app_ui::src::theme::theme();
    let mut card = div()
        .w(px(400.0))
        .p(px(16.0))
        .rounded(px(12.0))
        .border_1()
        .border_color(th.line)
        .bg(th.bg)
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(div().text_sm().text_color(th.text_strong).child(state.title_key()));
    if let Some(status) = state.status_key() {
        card = card.child(div().text_xs().text_color(th.warning).child(status));
    }
    card.child(
        div()
            .flex()
            .justify_end()
            .gap(px(8.0))
            .child(
                div()
                    .px(px(12.0))
                    .py(px(6.0))
                    .rounded(px(8.0))
                    .bg(th.send_bg)
                    .text_xs()
                    .text_color(th.send_icon)
                    .child(state.primary_label_key()),
            ),
    )
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn derives_guidance_title_action_label_and_status() {
        let mut g = GuidanceView {
            platform: "darwin".into(),
            kind: "permission".into(),
            phase: "idle".into(),
            can_request: true,
            ..Default::default()
        };
        assert_eq!(primary_action(&g), "request");
        assert_eq!(primary_label_key(&g), "screenshot.guidance.request");
        g.can_request = false;
        assert_eq!(primary_action(&g), "settings");
        g.settings_opened = true;
        assert_eq!(primary_action(&g), "check");
        assert_eq!(primary_label_key(&g), "screenshot.guidance.check");
        g.phase = "ready".into();
        assert_eq!(primary_action(&g), "continue");
        assert_eq!(title_key(&g, false, false), "screenshot.guidance.readyTitle");
        assert_eq!(title_key(&g, true, false), "screenshot.guidance.restartTitle");

        g.phase = "idle".into();
        g.platform = "win32".into();
        assert_eq!(primary_action(&g), "check");
        assert_eq!(primary_label_key(&g), "screenshot.guidance.retry");
        g.notice = Some("not-ready".into());
        assert_eq!(status_key(&g, false), Some("screenshot.guidance.blocked"));
        assert_eq!(status_key(&g, true), Some("screenshot.guidance.actionFailed"));
    }
}
