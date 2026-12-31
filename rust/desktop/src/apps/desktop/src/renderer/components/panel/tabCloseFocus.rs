//! Port of `apps/desktop/src/renderer/components/panel/tabCloseFocus.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/components/panel/tabCloseFocus.ts";
pub const TS_LINES: usize = 22;

pub const TS_FUNCTIONS: &[&str] = &["focusClosedPanelToggle", "focusAfterTabClose"];

/// Minimal view of the DOM focus candidates the TS code queries.
pub trait FocusDom {
    fn panel_toggle_visible(&self) -> bool;
    fn focus_panel_toggle(&mut self);
    fn visible_panel_candidates(&self) -> Vec<String>;
    fn focus_candidate(&mut self, candidate: &str);
    fn active_tab_main(&self) -> Option<String>;
    fn focus_tab_main(&mut self, tab: &str);
}

#[derive(Clone, Debug, Default)]
pub struct DesktopFocusDom {
    pub toggle_visible: bool,
    pub candidates: Vec<String>,
    pub active_tab: Option<String>,
    pub focused: Option<String>,
}

impl FocusDom for DesktopFocusDom {
    fn panel_toggle_visible(&self) -> bool { self.toggle_visible }
    fn focus_panel_toggle(&mut self) { self.focused = Some("panel-toggle".to_string()); }
    fn visible_panel_candidates(&self) -> Vec<String> { self.candidates.clone() }
    fn focus_candidate(&mut self, candidate: &str) { self.focused = Some(candidate.to_string()); }
    fn active_tab_main(&self) -> Option<String> { self.active_tab.clone() }
    fn focus_tab_main(&mut self, tab: &str) { self.focused = Some(tab.to_string()); }
}

pub fn focus_closed_panel_toggle(dom: &mut dyn FocusDom) -> bool {
    if dom.panel_toggle_visible() {
        dom.focus_panel_toggle();
        return true;
    }
    if let Some(first) = dom.visible_panel_candidates().into_iter().next() {
        dom.focus_candidate(&first);
        return true;
    }
    false
}

pub fn focus_after_tab_close(dom: &mut dyn FocusDom) -> bool {
    if let Some(tab) = dom.active_tab_main() {
        dom.focus_tab_main(&tab);
        return true;
    }
    focus_closed_panel_toggle(dom)
}

#[cfg(test)]
mod tests {
    use super::{focus_after_tab_close, focus_closed_panel_toggle, FocusDom};

    #[derive(Default)]
    struct Dom {
        toggle_visible: bool,
        candidates: Vec<String>,
        active_tab: Option<String>,
        focused: Vec<String>,
    }
    impl FocusDom for Dom {
        fn panel_toggle_visible(&self) -> bool { self.toggle_visible }
        fn focus_panel_toggle(&mut self) { self.focused.push("toggle".into()); }
        fn visible_panel_candidates(&self) -> Vec<String> { self.candidates.clone() }
        fn focus_candidate(&mut self, c: &str) { self.focused.push(c.into()); }
        fn active_tab_main(&self) -> Option<String> { self.active_tab.clone() }
        fn focus_tab_main(&mut self, t: &str) { self.focused.push(t.into()); }
    }

    #[test]
    fn prefers_active_tab_then_panel_toggle() {
        let mut d = Dom { active_tab: Some("t1".into()), toggle_visible: true, ..Default::default() };
        assert!(focus_after_tab_close(&mut d));
        assert_eq!(d.focused, vec!["t1"]);
        let mut d2 = Dom { toggle_visible: false, candidates: vec!["sa-back".into()], ..Default::default() };
        assert!(focus_closed_panel_toggle(&mut d2));
        assert_eq!(d2.focused, vec!["sa-back"]);
    }
}