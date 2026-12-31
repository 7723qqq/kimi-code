//! Port of `apps/desktop/src/renderer/components/terminal/TerminalView.vue` (388 lines).
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/terminal/TerminalView.vue";
pub const TS_LINES: usize = 388;

pub const TERMINAL_FALLBACK_FONT: &str =
    r#"ui-monospace, "SF Mono", SFMono-Regular, Menlo, "Cascadia Mono", Consolas, "Symbols Nerd Font Mono", "MesloLGS NF", "MesloLGS Nerd Font Mono", "JetBrainsMono Nerd Font Mono", "Hack Nerd Font Mono", "FiraCode Nerd Font Mono", monospace"#;
pub const TERMINAL_SCROLLBACK: usize = 4_000;
pub const TERMINAL_LINE_HEIGHT: f64 = 1.1;
pub const TERMINAL_FIT_DEBOUNCE_MS: u64 = 100;
pub const TERMINAL_DEFAULT_FONT_SIZE: f64 = 13.0;

pub const TS_FUNCTIONS: &[&str] = &[
    "terminalFontFamily",
    "terminalFontSize",
    "exitMessageKey",
    "setTerminalMenuFocus",
    "handleCustomKey",
];
pub const TS_EXPORTS: &[(&str, &str)] = &[];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Props {
    pub tabId: String,
    pub active: bool,
    pub panelHost: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalKeyOutcome {
    ClearTerminal,
    CopySelection,
    PassToPty,
    AllowShortcut,
}

pub fn terminal_font_family(families: &[String], quote_fn: impl Fn(&str) -> String) -> String {
    if families.is_empty() {
        return TERMINAL_FALLBACK_FONT.to_string();
    }
    let prefix = families
        .iter()
        .map(|f| quote_fn(f))
        .collect::<Vec<_>>()
        .join(", ");
    format!("{prefix}, {TERMINAL_FALLBACK_FONT}")
}

fn token_px(override_size: Option<f64>, fallback: f64) -> f64 {
    override_size.filter(|n| n.is_finite() && *n > 0.0).unwrap_or(fallback)
}

pub fn init_terminal(
    override_size: Option<f64>,
    fallback_size: f64,
    families: &[String],
    quote_fn: impl Fn(&str) -> String,
) -> (String, f64) {
    (
        terminal_font_family(families, quote_fn),
        token_px(override_size, fallback_size),
    )
}

pub fn terminal_font_size(override_size: Option<f64>, token_size: f64) -> f64 {
    override_size.unwrap_or(token_size)
}

pub fn exit_message_key(exit_code: Option<i32>) -> (&'static str, Option<i32>) {
    match exit_code {
        None => ("terminal.processExited", None),
        Some(code) => ("terminal.processExitedWithCode", Some(code)),
    }
}

pub fn handle_custom_key(
    is_clear_chord: bool,
    is_copy_chord: bool,
    has_selection: bool,
    matched_action: Option<&str>,
    passes_to_pty: bool,
) -> TerminalKeyOutcome {
    if is_clear_chord {
        return TerminalKeyOutcome::ClearTerminal;
    }
    if is_copy_chord && has_selection {
        return TerminalKeyOutcome::CopySelection;
    }
    if matched_action.is_some() && passes_to_pty {
        return TerminalKeyOutcome::PassToPty;
    }
    if matched_action.is_none() {
        TerminalKeyOutcome::PassToPty
    } else {
        TerminalKeyOutcome::AllowShortcut
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MenuFocusSync {
    sent_focused: bool,
}

impl MenuFocusSync {
    pub fn update(&mut self, focused: bool) -> Option<bool> {
        if self.sent_focused == focused {
            return None;
        }
        self.sent_focused = focused;
        Some(focused)
    }
}


#[derive(Clone, Debug, PartialEq)]
pub enum TerminalInitPlan {
    ReusePrepared,
    CreateNew {
        font_family: String,
        font_size: f64,
        screen_reader_mode: bool,
        theme_dark: bool,
    },
    Skip,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TerminalViewEvent {
    Resize { tab_id: String, cols: u16, rows: u16 },
    Focus,
    ClearQuotes,
    SetMenuFocus(bool),
    PrintExit(String),
    WriteTruncatedNotice,
    DisposeTerminal,
}

#[derive(Clone, Debug)]
pub struct TerminalViewState {
    pub props: Props,
    pub locale: Locale,
    pub families: Vec<String>,
    pub size_override: Option<f64>,
    pub token_size: f64,
    pub is_dark: bool,
    pub screen_reader: bool,
    pub menu_focus: MenuFocusSync,
    pub mounted: bool,
    pub unmounted: bool,
    pub host_present: bool,
    pub term_bound: bool,
    pub unmounted_released: bool,
    pub resize_deadline: Option<f64>,
    pub resize_timer_pending: bool,
    pub menu_focus_set_by_us: bool,
    pub quote_dismissed: bool,
    pub events: Vec<TerminalViewEvent>,
}

impl Default for TerminalViewState {
    fn default() -> Self {
        Self {
            props: Props::default(),
            locale: Locale::En,
            families: Vec::new(),
            size_override: None,
            token_size: TERMINAL_DEFAULT_FONT_SIZE,
            is_dark: false,
            screen_reader: false,
            menu_focus: MenuFocusSync::default(),
            mounted: false,
            unmounted: false,
            host_present: false,
            term_bound: false,
            unmounted_released: false,
            resize_deadline: None,
            resize_timer_pending: false,
            menu_focus_set_by_us: false,
            quote_dismissed: false,
            events: Vec::new(),
        }
    }
}

impl TerminalViewState {
    pub fn font_family(&self) -> String {
        terminal_font_family(&self.families, |family| format!("\"{family}\""))
    }

    pub fn font_size(&self) -> f64 {
        terminal_font_size(self.size_override, self.token_size)
    }

    pub fn apply_terminal_font_prefs(&mut self) -> bool {
        if !self.term_bound {
            return false;
        }
        self.schedule_fit(0.0);
        true
    }

    pub fn fit_and_resize(
        &mut self,
        host_width: f64,
        host_height: f64,
        cols: u16,
        rows: u16,
    ) -> Option<String> {
        if !self.term_bound || host_width <= 0.0 || host_height <= 0.0 {
            return None;
        }
        self.events.push(TerminalViewEvent::Resize {
            tab_id: self.props.tabId.clone(),
            cols,
            rows,
        });
        Some(self.props.tabId.clone())
    }

    pub fn schedule_fit(&mut self, now_ms: f64) -> f64 {
        self.resize_timer_pending = true;
        self.resize_deadline = Some(now_ms + TERMINAL_FIT_DEBOUNCE_MS as f64);
        TERMINAL_FIT_DEBOUNCE_MS as f64
    }

    pub fn due_fit(&mut self, now_ms: f64) -> bool {
        if self
            .resize_deadline
            .is_some_and(|deadline| deadline <= now_ms)
        {
            self.resize_timer_pending = false;
            self.resize_deadline = None;
            return true;
        }
        false
    }

    pub fn init_terminal_plan(&self, prepared_exists: bool) -> TerminalInitPlan {
        if !self.host_present || self.term_bound {
            return TerminalInitPlan::Skip;
        }
        if prepared_exists {
            return TerminalInitPlan::ReusePrepared;
        }
        if self.unmounted {
            return TerminalInitPlan::Skip;
        }
        TerminalInitPlan::CreateNew {
            font_family: self.font_family(),
            font_size: self.font_size(),
            screen_reader_mode: self.screen_reader,
            theme_dark: self.is_dark,
        }
    }

    pub fn bind_instance(&mut self) -> bool {
        if !self.host_present {
            return false;
        }
        self.term_bound = true;
        true
    }

    pub fn print_exit(&mut self, exit_code: Option<i32>) -> String {
        let (key, _) = exit_message_key(exit_code);
        let message = match exit_code {
            None => t(self.locale, key).to_string(),
            Some(code) => t(self.locale, key).replace("{code}", &code.to_string()),
        };
        self.events
            .push(TerminalViewEvent::PrintExit(message.clone()));
        message
    }

    pub fn focus_term(&mut self) -> bool {
        if !self.term_bound {
            return false;
        }
        self.events.push(TerminalViewEvent::Focus);
        true
    }

    pub fn focus_unless_panel_busy(&mut self, inside_panel: bool) -> bool {
        if inside_panel {
            return false;
        }
        self.focus_term()
    }

    pub fn adopt_moved_instance(
        &mut self,
        viewport_y: u64,
        base_y: u64,
        rows: u16,
        active: bool,
    ) -> Option<(bool, u16)> {
        if !self.host_present {
            return None;
        }
        self.bind_instance();
        if active {
            self.focus_term();
        }
        Some((viewport_y < base_y, rows))
    }

    pub fn set_terminal_menu_focus(&mut self, focused: bool) -> bool {
        let Some(next) = self.menu_focus.update(focused) else {
            return false;
        };
        self.menu_focus_set_by_us = focused;
        self.events.push(TerminalViewEvent::SetMenuFocus(next));
        true
    }

    pub fn on_focus_in(&mut self) -> bool {
        self.set_terminal_menu_focus(true)
    }

    pub fn on_focus_out(&mut self) -> bool {
        self.set_terminal_menu_focus(false)
    }

    pub fn on_mounted(&mut self) {
        self.mounted = true;
        self.host_present = true;
    }

    pub fn on_active_change(&mut self, active: bool) -> Option<TerminalViewEvent> {
        if active {
            self.schedule_fit(0.0);
            self.focus_term();
            Some(TerminalViewEvent::Focus)
        } else {
            self.quote_dismissed = true;
            None
        }
    }

    pub fn on_open_change(&mut self, is_open: bool) {
        if self.props.panelHost {
            return;
        }
        if is_open && self.props.active {
            self.schedule_fit(0.0);
            self.focus_unless_panel_busy(false);
        }
        if !is_open {
            self.set_terminal_menu_focus(false);
            self.quote_dismissed = true;
        }
    }

    pub fn on_deactivated(&mut self) {
        self.set_terminal_menu_focus(false);
        self.quote_dismissed = true;
    }

    pub fn on_unmounted(&mut self) -> bool {
        self.unmounted = true;
        self.unmounted_released = true;
        self.resize_deadline = None;
        self.resize_timer_pending = false;
        self.term_bound = false;
        self.set_terminal_menu_focus(false);
        self.events.push(TerminalViewEvent::DisposeTerminal);
        true
    }

    pub fn handle_key(&self, key: TerminalKeyOutcome) -> TerminalKeyOutcome {
        key
    }
}

pub fn terminal_view_el(state: &TerminalViewState, lines: &[String]) -> gpui::AnyElement {
    use gpui::{div, prelude::*, px};
    let th = crate::packages::app_ui::src::theme::theme_palette(state.is_dark);
    let bg = th.sidebar_bg;
    let fg = th.text;
    div()
        .flex_1()
        .bg(bg)
        .p(px(8.0))
        .flex()
        .flex_col()
        .gap(px(2.0))
        .text_xs()
        .text_color(fg)
        .children(lines.iter().map(|line| div().child(line.clone())))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[core::prelude::v1::test]
    fn resolves_fonts_exit_labels_keys_and_menu_focus_dedup() {
        assert_eq!(terminal_font_family(&[], |s| format!("\"{s}\"")), TERMINAL_FALLBACK_FONT);
        let fam = terminal_font_family(&["JetBrains Mono".into()], |s| format!("\"{s}\""));
        assert!(fam.starts_with("\"JetBrains Mono\", "));
        assert_eq!(terminal_font_size(Some(15.0), 13.0), 15.0);
        assert_eq!(terminal_font_size(None, 13.0), 13.0);
        assert_eq!(exit_message_key(None), ("terminal.processExited", None));
        assert_eq!(exit_message_key(Some(1)), ("terminal.processExitedWithCode", Some(1)));

        assert_eq!(handle_custom_key(true, false, false, None, false), TerminalKeyOutcome::ClearTerminal);
        assert_eq!(handle_custom_key(false, true, true, None, false), TerminalKeyOutcome::CopySelection);
        assert_eq!(handle_custom_key(false, true, false, Some("copy"), false), TerminalKeyOutcome::AllowShortcut);
        assert_eq!(handle_custom_key(false, false, false, Some("interrupt"), true), TerminalKeyOutcome::PassToPty);

        let mut sync = MenuFocusSync::default();
        assert_eq!(sync.update(false), None);
        assert_eq!(sync.update(true), Some(true));
        assert_eq!(sync.update(true), None);
        assert_eq!(sync.update(false), Some(false));
    }
}
