//! Port of `apps/desktop/src/renderer/lib/browserTabVisibility.ts`.
#![allow(dead_code, unused_imports, unused_variables, non_snake_case, non_upper_case_globals)]

use crate::prelude::*;

pub const TS_SOURCE: &str = "apps/desktop/src/renderer/lib/browserTabVisibility.ts";
pub const TS_LINES: usize = 31;

pub const TS_FUNCTIONS: &[&str] = &["showBrowserTab", "openBrowserLinkTab"];

pub trait BrowserPanel {
    fn active_tab_id(&self) -> Option<String>;
    fn session_browser_tabs(&self, session_id: &str) -> Vec<String>;
    fn activate_tab(&mut self, tab_id: &str);
}

pub fn show_browser_tab(
    panel: &mut dyn BrowserPanel,
    session_id: &str,
    viewed_session_id: Option<&str>,
    tab_id: Option<&str>,
) -> Result<(), String> {
    if Some(session_id) != viewed_session_id {
        return Err("This session is not being viewed.".into());
    }
    let tabs = panel.session_browser_tabs(session_id);
    let target = match tab_id {
        Some(id) => tabs.iter().find(|t| t.as_str() == id).cloned(),
        None => {
            let active = panel.active_tab_id();
            active
                .and_then(|a| tabs.iter().find(|t| **t == a).cloned())
                .or_else(|| tabs.last().cloned())
        }
    };
    let Some(target) = target else {
        return Err(match tab_id {
            Some(id) => format!("Browser tab \"{id}\" does not exist."),
            None => "No Browser tab is open.".into(),
        });
    };
    panel.activate_tab(&target);
    Ok(())
}

pub trait BrowserLinkPanel {
    fn panel_tab_ids(&self) -> Vec<String>;
    fn browser_tab_owner(&self, source_id: &str) -> Option<(String, String)>;
    fn add_session_browser_tab(&mut self, session_id: &str, browser_id: &str, owner_tab_id: &str) -> String;
    fn activate_tab(&mut self, tab_id: &str);
}

pub fn open_browser_link_tab(
    panel: &mut dyn BrowserLinkPanel,
    source_id: &str,
    url: &str,
    navigate: &mut dyn FnMut(&str, &str) -> Result<(), String>,
    background: bool,
) -> Result<bool, String> {
    let Some((owner_session, owner_tab)) = panel.browser_tab_owner(source_id) else {
        return Ok(false);
    };
    let current = panel.panel_tab_ids().iter().any(|id| *id == owner_tab);
    let browser_id = format!("browser-{}", panel.panel_tab_ids().len() + 1);
    let tab = panel.add_session_browser_tab(&owner_session, &browser_id, &owner_tab);
    if current && !background {
        panel.activate_tab(&tab);
    }
    navigate(&browser_id, url)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::{open_browser_link_tab, show_browser_tab, BrowserLinkPanel, BrowserPanel};

    #[derive(Default)]
    struct Panel {
        active: Option<String>,
        tabs: Vec<String>,
        panel_ids: Vec<String>,
        owner: Option<(String, String)>,
        activated: Vec<String>,
        added: Vec<(String, String, String)>,
    }
    impl BrowserPanel for Panel {
        fn active_tab_id(&self) -> Option<String> { self.active.clone() }
        fn session_browser_tabs(&self, _s: &str) -> Vec<String> { self.tabs.clone() }
        fn activate_tab(&mut self, id: &str) { self.activated.push(id.into()); }
    }
    impl BrowserLinkPanel for Panel {
        fn panel_tab_ids(&self) -> Vec<String> { self.panel_ids.clone() }
        fn browser_tab_owner(&self, _s: &str) -> Option<(String, String)> { self.owner.clone() }
        fn add_session_browser_tab(&mut self, s: &str, b: &str, o: &str) -> String {
            self.added.push((s.into(), b.into(), o.into()));
            b.into()
        }
        fn activate_tab(&mut self, id: &str) { self.activated.push(id.into()); }
    }

    #[test]
    fn selects_active_or_last_tab() {
        let mut p = Panel { active: Some("t2".into()), tabs: vec!["t1".into(), "t2".into()], ..Default::default() };
        show_browser_tab(&mut p, "s", Some("s"), None).unwrap();
        assert_eq!(p.activated, vec!["t2"]);
        let err = show_browser_tab(&mut p, "s", Some("other"), None).unwrap_err();
        assert!(err.contains("not being viewed"));
    }

    #[test]
    fn opens_link_tab_when_owner_exists() {
        let mut p = Panel {
            panel_ids: vec!["t1".into()],
            owner: Some(("s".into(), "t1".into())),
            ..Default::default()
        };
        let mut nav = |_b: &str, u: &str| {
            assert_eq!(u, "https://x");
            Ok(())
        };
        assert_eq!(open_browser_link_tab(&mut p, "src", "https://x", &mut nav, false), Ok(true));
        assert_eq!(p.activated.len(), 1);
        assert_eq!(open_browser_link_tab(&mut Panel::default(), "src", "https://x", &mut nav, false), Ok(false));
    }
}