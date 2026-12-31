//! Port of `apps/desktop/src/renderer/composables/useSessionInfoLayout.ts`.
#![allow(dead_code, unused_imports, non_snake_case, non_upper_case_globals)]

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/composables/useSessionInfoLayout.ts";
pub const TS_LINES: usize = 87;
pub const SESSION_INFO_SIDEBAR_WIDTH: f64 = 280.0;
pub const SESSION_INFO_MIN_CONVERSATION_WIDTH: f64 = 680.0;
pub const SESSION_INFO_SIDEBAR_THRESHOLD: f64 = SESSION_INFO_SIDEBAR_WIDTH + SESSION_INFO_MIN_CONVERSATION_WIDTH;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionInfoMode { Sidebar, Floating }

pub fn session_info_mode_for_width(width: f64) -> SessionInfoMode {
    if width >= SESSION_INFO_SIDEBAR_THRESHOLD { SessionInfoMode::Sidebar } else { SessionInfoMode::Floating }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionInfoPanelInput {
    pub enabled: bool,
    pub eligible: bool,
    pub active_session_id: Option<String>,
}

pub fn session_info_panel_visible(input: &SessionInfoPanelInput) -> bool {
    input.enabled && input.eligible && input.active_session_id.is_some()
}

#[derive(Clone, Debug)]
pub struct SessionInfoLayoutInput {
    pub conversation_width: f64,
    pub active_session_id: Option<String>,
    pub right_panel_open: bool,
    pub eligible: bool,
}

#[derive(Clone, Debug)]
pub struct SessionInfoLayout {
    pub enabled: bool,
    pub beside_panel: bool,
    pub floating_open: bool,
    pub mode: SessionInfoMode,
    last_right_panel_open: bool,
}

pub fn use_session_info_layout(
    enabled: bool,
    beside_panel: bool,
    input: &SessionInfoLayoutInput,
) -> SessionInfoLayout {
    SessionInfoLayout::new(enabled, beside_panel, input)
}

pub fn use_session_info_motion(
    previous: Option<&SessionInfoMotionInput>,
    current: &SessionInfoMotionInput,
) -> bool {
    next_session_info_motion(previous, current)
}

impl SessionInfoLayout {
    pub fn new(enabled: bool, beside_panel: bool, input: &SessionInfoLayoutInput) -> Self {
        Self { enabled, beside_panel, floating_open: false, mode: session_info_mode_for_width(input.conversation_width), last_right_panel_open: input.right_panel_open }
    }

    pub fn update(&mut self, input: &SessionInfoLayoutInput) {
        let next_mode = session_info_mode_for_width(input.conversation_width);
        if next_mode != self.mode || input.right_panel_open != self.last_right_panel_open {
            self.floating_open = false;
        }
        self.mode = next_mode;
        self.last_right_panel_open = input.right_panel_open;
    }

    pub fn visible(&self, input: &SessionInfoLayoutInput, active_session_id: Option<&str>) -> bool {
        let enabled = if self.mode == SessionInfoMode::Floating { self.floating_open } else { self.enabled && (!input.right_panel_open || self.beside_panel) };
        session_info_panel_visible(&SessionInfoPanelInput { enabled, eligible: input.eligible, active_session_id: active_session_id.map(str::to_string) })
    }

    pub fn set_enabled(&mut self, value: bool) { self.enabled = value; }

    pub fn toggle(&mut self, input: &SessionInfoLayoutInput) {
        if self.mode == SessionInfoMode::Floating {
            self.floating_open = !self.floating_open;
            if self.floating_open && input.right_panel_open && !self.enabled { self.set_enabled(true); }
            return;
        }
        if !input.right_panel_open {
            self.set_enabled(!self.enabled);
            return;
        }
        let show = !(self.enabled && self.beside_panel);
        self.beside_panel = show;
        if show && !self.enabled { self.set_enabled(true); }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionInfoMotionInput {
    pub shown: bool,
    pub mode: SessionInfoMode,
    pub active_session_id: Option<String>,
    pub eligible: bool,
    pub right_panel_open: bool,
    pub layout_moving: bool,
}

pub fn next_session_info_motion(previous: Option<&SessionInfoMotionInput>, current: &SessionInfoMotionInput) -> bool {
    let Some(previous) = previous else { return false; };
    let same_context = current.active_session_id == previous.active_session_id && current.eligible == previous.eligible;
    let follows_layout = current.mode != previous.mode || current.right_panel_open != previous.right_panel_open;
    (current.shown != previous.shown || current.mode != previous.mode) && same_context && (!follows_layout || current.layout_moving)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn computes_modes_visibility_toggle_and_motion() {
        assert_eq!(session_info_mode_for_width(959.0), SessionInfoMode::Floating);
        assert_eq!(session_info_mode_for_width(960.0), SessionInfoMode::Sidebar);
        assert!(!session_info_panel_visible(&SessionInfoPanelInput { enabled: true, eligible: true, active_session_id: None }));
        assert!(session_info_panel_visible(&SessionInfoPanelInput { enabled: true, eligible: true, active_session_id: Some("s".into()) }));
        let floating_input = SessionInfoLayoutInput { conversation_width: 500.0, active_session_id: Some("s".into()), right_panel_open: false, eligible: true };
        let mut layout = SessionInfoLayout::new(true, false, &floating_input);
        assert!(!layout.visible(&floating_input, Some("s")));
        layout.toggle(&floating_input);
        assert!(layout.visible(&floating_input, Some("s")));
        layout.toggle(&floating_input);
        assert!(!layout.floating_open);
        let side_input = SessionInfoLayoutInput { conversation_width: 1000.0, active_session_id: Some("s".into()), right_panel_open: true, eligible: true };
        let mut side = SessionInfoLayout::new(true, false, &side_input);
        assert!(!side.visible(&side_input, Some("s")));
        side.toggle(&side_input);
        assert!(side.beside_panel && side.visible(&side_input, Some("s")));
        side.toggle(&side_input);
        assert!(!side.visible(&side_input, Some("s")));
        let open_no_panel = SessionInfoLayoutInput { right_panel_open: false, ..side_input.clone() };
        side.toggle(&open_no_panel);
        assert!(!side.enabled);
        let prev = SessionInfoMotionInput { shown: false, mode: SessionInfoMode::Floating, active_session_id: Some("s".into()), eligible: true, right_panel_open: false, layout_moving: true };
        let cur = SessionInfoMotionInput { shown: true, mode: SessionInfoMode::Floating, ..prev.clone() };
        assert!(next_session_info_motion(Some(&prev), &cur));
        let move_mode = SessionInfoMotionInput { mode: SessionInfoMode::Sidebar, layout_moving: false, ..cur.clone() };
        assert!(!next_session_info_motion(Some(&prev), &move_mode));
        let moving = SessionInfoMotionInput { layout_moving: true, ..move_mode };
        assert!(next_session_info_motion(Some(&prev), &moving));
    }
}