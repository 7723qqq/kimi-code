//! Port of `apps/desktop/src/renderer/lib/browserLiveView.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/browserLiveView.ts";
pub const TS_LINES: usize = 29;

pub const TS_FUNCTIONS: &[&str] = &["createBrowserLiveView", "browserControlOutOfView"];

pub trait LivePanel {
    fn panel_visible(&self) -> bool;
    fn active_tab_id(&self) -> Option<String>;
    fn session_browser_tabs(&self, session_id: &str) -> Vec<LiveTab>;
    fn activate_tab(&mut self, tab_id: &str);
}

#[derive(Clone, Debug, PartialEq)]
pub struct LiveTab {
    pub id: String,
    pub controlled_status: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrowserLiveViewState {
    pub visible: bool,
    pub tab_id: String,
}

fn controlled_tab(panel: &dyn LivePanel, session_id: &str) -> Option<LiveTab> {
    panel
        .session_browser_tabs(session_id)
        .into_iter()
        .find(|tab| tab.controlled_status.as_deref() == Some("running"))
}

pub fn browser_live_view_state(
    panel: &dyn LivePanel,
    active_session_id: Option<&str>,
    session_id: &str,
) -> Option<BrowserLiveViewState> {
    if Some(session_id) != active_session_id {
        return None;
    }
    let tab = controlled_tab(panel, session_id)?;
    Some(BrowserLiveViewState {
        visible: panel.panel_visible() && panel.active_tab_id().as_deref() == Some(tab.id.as_str()),
        tab_id: tab.id,
    })
}

pub fn show_browser_live_view(
    panel: &mut dyn LivePanel,
    active_session_id: Option<&str>,
    session_id: &str,
) -> bool {
    if Some(session_id) != active_session_id {
        return false;
    }
    if let Some(tab) = controlled_tab(panel, session_id) {
        panel.activate_tab(&tab.id);
        return true;
    }
    false
}

pub fn browser_control_out_of_view(panel: &dyn LivePanel, active_session_id: Option<&str>) -> bool {
    match active_session_id {
        Some(sid) => !panel.panel_visible() && controlled_tab(panel, sid).is_some(),
        None => false,
    }
}

pub fn create_browser_live_view<'a>(panel: &'a mut dyn LivePanel) -> &'a mut dyn LivePanel {
    panel
}

#[cfg(test)]
mod tests {
    use super::{
        browser_control_out_of_view, browser_live_view_state, show_browser_live_view, LivePanel,
        LiveTab,
    };

    #[derive(Default)]
    struct Panel {
        visible: bool,
        active: Option<String>,
        tabs: Vec<LiveTab>,
        activated: Vec<String>,
    }
    impl LivePanel for Panel {
        fn panel_visible(&self) -> bool { self.visible }
        fn active_tab_id(&self) -> Option<String> { self.active.clone() }
        fn session_browser_tabs(&self, _s: &str) -> Vec<LiveTab> { self.tabs.clone() }
        fn activate_tab(&mut self, id: &str) { self.activated.push(id.into()); }
    }

    #[test]
    fn reports_state_only_for_active_session() {
        let p = Panel {
            visible: true,
            active: Some("b".into()),
            tabs: vec![
                LiveTab { id: "a".into(), controlled_status: Some("running".into()) },
                LiveTab { id: "b".into(), controlled_status: None },
            ],
            ..Default::default()
        };
        let state = browser_live_view_state(&p, Some("s"), "s").unwrap();
        assert_eq!(state.tab_id, "a");
        assert!(!state.visible);
        assert!(browser_live_view_state(&p, Some("s"), "other").is_none());
        let p2 = Panel { visible: false, tabs: p.tabs.clone(), ..Default::default() };
        assert!(browser_control_out_of_view(&p2, Some("s")));
    }

    #[test]
    fn show_activates_running_controlled_tab() {
        let mut p = Panel {
            tabs: vec![LiveTab { id: "a".into(), controlled_status: Some("running".into()) }],
            ..Default::default()
        };
        assert!(show_browser_live_view(&mut p, Some("s"), "s"));
        assert_eq!(p.activated, vec!["a"]);
        assert!(!show_browser_live_view(&mut p, Some("x"), "s"));
    }
}